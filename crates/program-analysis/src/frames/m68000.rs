//! MC68000 user and supervisor frames. M68000PRM §§2.2 and 4,
//! especially LINK, MOVE, MOVEM, UNLK, BSR, JSR and RTS.
use super::{Contract, Effect, Error, Machine, Proof, State, Violation};
use crate::{
    ByteSpan,
    memory::m68000::{bus, slots},
};
use ::m68000::{
    AddressRegister::{self as A, A7},
    AddressSize, AnalysisPoint, BranchKind, CodeLocation, DataRegister, EffectiveAddress as Ea,
    Instruction as I, Mc68000, MoveMultipleDirection as Direction, OperandSize as Size,
    PrivilegeMode,
    Register::{self as R, Address, Data},
    RegisterMask, SemanticError,
};
use typed_isa_core::PathStep;
type Frame = State<R>;

mod memory;
pub use memory::{MemoryError, MemoryPlacement, MemoryProof, verify_leaf_with_memory};

#[cfg(kani)]
mod proofs;

/// Check a routine entered with a four-byte subroutine return record at
/// the selected A7. The caller supplies a known bank, an even SP and
/// one declaration per external BSR or direct JSR. Only D0-D7 and A0-A6
/// can be listed in the register contracts. Code uses the 24-bit bus.
/// Immediate MOVE and MOVEA can replace a register or push a value.
/// No constant establishes an arbitrary incoming register identity.
/// See [verify_leaf_with_memory] for absolute data operands.
pub fn verify(
    code: &[(CodeLocation, I)],
    entry: AnalysisPoint,
    contract: &Contract<'_, AnalysisPoint, R>,
) -> Result<Proof, Error<SemanticError>> {
    super::verify::<Mc68000>(code, entry, contract)
}

/// Locally verified body for [super::verify_calls].
pub type Routine = super::Routine<Mc68000, R>;

/// Check the same obligations as [verify] and retain the evidence
/// needed to close the direct calls with [super::verify_calls].
pub fn certify(
    code: &[(CodeLocation, I)],
    entry: AnalysisPoint,
    contract: &Contract<'_, AnalysisPoint, R>,
) -> Result<Routine, Error<SemanticError>> {
    super::nested::certify::<Mc68000, Mc68000>(code, entry, contract)
}

fn ordered() -> impl Iterator<Item = R> {
    DataRegister::ALL
        .into_iter()
        .map(Data)
        .chain(A::ALL.into_iter().map(Address))
}

fn multiple(
    s: &mut Frame,
    load: bool,
    size: AddressSize,
    mask: RegisterMask,
) -> Result<(), Violation> {
    let width = if size == AddressSize::Long { 4 } else { 2 };
    let total = mask.bits().count_ones() * width;
    if !load {
        s.reserve(total)?;
    }
    // Use the same architectural slot as the per-register memory query.
    for (r, i) in slots(mask, !load) {
        let offset = i * width;
        if load {
            // MOVEM.W sign extends. On postincrement the final A7
            // supersedes any value loaded for the base register.
            let value = s.load(offset, width)?.filter(|_| width == 4);
            if r != Address(A7) {
                s.set(r, value);
            }
        } else {
            // The original A7 has no incoming general-register identity.
            s.store(offset, width, s.get(r).filter(|_| width == 4))?;
        }
    }
    if load {
        s.release(total)?;
    }
    Ok(())
}

fn register(e: Ea) -> Option<R> {
    match e {
        Ea::DataRegister(d) => Some(Data(d)),
        Ea::AddressRegister(a) => Some(Address(a)),
        _ => None,
    }
}

fn movement(s: &mut Frame, size: Size, src: Ea, dst: Ea) -> Result<(), Violation> {
    let width = match size {
        Size::Long => 4,
        Size::Word => 2,
        Size::Byte => 1,
    };
    let step = width.max(2);
    // Immediate data comes from the instruction stream. It has no data
    // address to authorize and cannot carry a register or frame pointer.
    let direct = |from| match from {
        Ea::Immediate(value) if value.size() == size => Ok(None),
        _ => register(from)
            .map(|r| s.get(r))
            .ok_or(Violation::Unsupported),
    };
    match (src, dst) {
        (from, Ea::AddressPredecrement(A7)) => {
            let value = direct(from)?;
            s.reserve(step)?;
            s.store(0, width, value.filter(|_| width == 4))
        }
        (_, Ea::AddressRegister(A7)) => Err(Violation::Stack),
        (src, to) => {
            let r = register(to).ok_or(Violation::Unsupported)?;
            let value = if src == Ea::AddressPostincrement(A7) {
                let v = s.load(0, width)?;
                s.release(step)?;
                v
            } else {
                direct(src)?
            };
            s.set(r, value.filter(|_| width == 4));
            Ok(())
        }
    }
}

impl Machine for Mc68000 {
    type Reg = R;
    type Kind = ();
    const ALIGN: u32 = 2;
    fn stack(_: AnalysisPoint, _: ()) -> super::StackConvention {
        super::StackConvention::MC68000
    }
    // The incoming RTS record must fit too.
    fn limit(_: AnalysisPoint, _: ()) -> u32 {
        0x0100_0000 - 4
    }
    fn domain(at: AnalysisPoint) -> Option<Vec<R>> {
        (at.privilege != PrivilegeMode::Unknown).then(|| ordered().take(15).collect())
    }
    fn address(at: &CodeLocation, width: u32) -> Option<ByteSpan> {
        bus(*at, width)
    }
    fn effect(
        entry: AnalysisPoint,
        _: (),
        step: &PathStep<'_, Self>,
        s: &mut Frame,
    ) -> Result<Effect<()>, Violation> {
        if entry.privilege != step.point.privilege {
            return Err(Violation::Unsupported);
        }
        match *step.instruction {
            I::ReturnFromSubroutine => return Ok(Effect::Return),
            I::JumpSubroutine { .. }
            | I::Branch {
                kind: BranchKind::Subroutine,
                ..
            } => {
                return Ok(Effect::Call {
                    record: 4,
                    returns: (),
                });
            }
            I::Branch { .. } | I::Nop | I::Jump { .. } => {}
            I::DecrementBranch { register, .. }
            | I::MoveQuick {
                destination: register,
                ..
            } => s.set(Data(register), None),
            I::MoveMultiple {
                size,
                direction: Direction::RegistersToMemory,
                registers,
                effective_address: Ea::AddressPredecrement(A7),
            } => multiple(s, false, size, registers)?,
            I::MoveMultiple {
                size,
                direction: Direction::MemoryToRegisters,
                registers,
                effective_address: Ea::AddressPostincrement(A7),
            } => multiple(s, true, size, registers)?,
            I::Move {
                size,
                source,
                destination,
            } => movement(s, size, source, destination)?,
            I::MoveAddress {
                size,
                source,
                destination,
            } => movement(s, size.into(), source, Ea::AddressRegister(destination))?,
            I::AddQuick {
                immediate,
                destination: Ea::AddressRegister(A7),
                ..
            } => s.release(u32::from(immediate))?,
            I::SubtractQuick {
                immediate,
                destination: Ea::AddressRegister(A7),
                ..
            } => s.reserve(u32::from(immediate))?,
            I::Link {
                register: r,
                displacement: d,
            } if r != A7 && d <= 0 => {
                s.reserve(4)?;
                s.store(0, 4, s.get(Address(r)))?;
                s.mark(Address(r));
                s.reserve(u32::from(d.unsigned_abs()))?;
            }
            I::Unlink { register: r } if r != A7 => {
                s.unwind(Address(r))?;
                s.set(Address(r), s.load(0, 4)?);
                s.release(4)?;
            }
            _ => return Err(Violation::Unsupported),
        }
        Ok(Effect::Ordinary)
    }
}
