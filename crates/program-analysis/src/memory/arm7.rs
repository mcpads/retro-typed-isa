//! ARM7TDMI data operands, including conditional effects. The effective
//! address can differ from the word actually accessed. See [ARM DDI 0100I](https://documentation-service.arm.com/static/5f8dacc8f86e16515cdb865a),
//! sections A2.8, A4, A5 and A7. Assumes normal completion in ARMv4T.
//! Device mapping, predicate evaluation and IRQ conventions belong to the caller.
use super::{Error, MemoryProfile};
use crate::{
    ByteSpan, RegisterAnalysis,
    alignment::{
        self, Access,
        arm::{Rule, input, scalar_address},
    },
};
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiArm, Arm7TdmiThumb, ArmInstruction, BlockAddressing, Location,
    MemoryAddress, MemoryLocation, MemoryWidth, Register, RegisterLocation, ThumbInstruction,
};
use typed_isa_core::{AccessKind, LocationAccess, StaticSemantics, TypedIsa};

/// A single access on the path where its predicate holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transfer {
    /// Effective byte address before word alignment. For a block, the
    /// lowest word address, independent of write-back.
    pub effective_address: u32,
    /// Storage bytes touched by this transfer.
    pub bytes: ByteSpan,
    /// Right rotation applied to a loaded word, in bits. Zero for writes.
    pub rotate_right_bits: u8,
}

/// An original architectural access and its resolution when executed.
/// A missing input or unsupported transfer retains its own error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operand {
    /// The original symbolic memory location, direction and occurrence.
    pub source: LocationAccess<Location>,
    /// Concrete transfer or the reason it cannot be established.
    pub transfer: Result<Transfer, Error>,
}

impl Operand {
    /// Require a nonzero power-of-two layout alignment at the effective
    /// address and a naturally aligned transfer. A rotated load cannot
    /// certify a field starting at its unaligned effective address.
    /// Conditionality remains available on [Self::source].
    pub fn check_alignment(&self, alignment: u32) -> Result<Access, Error> {
        let transfer = self.transfer?;
        let address = transfer.effective_address;
        alignment::check(address, 1, alignment)?;
        if address != transfer.bytes.first() {
            return Err(Error::Misaligned {
                address,
                alignment: 4,
            });
        }
        Ok(Access {
            kind: self.source.kind,
            bytes: transfer.bytes,
        })
    }
}

#[derive(Clone, Copy)]
enum Instruction<'a> {
    Arm(&'a ArmInstruction),
    Thumb(&'a ThumbInstruction),
}

impl Instruction<'_> {
    // Literal facts name the actual bytes. Preserve the original offset
    // for rotation and reject wrap in either PC bias or displacement.
    fn literal(self, pc: u32) -> Result<u32, Error> {
        match self {
            Self::Arm(op) => {
                let base = pc.checked_add(8).ok_or(Error::Overflow)?;
                let address = op.pc_relative_address(pc).ok_or(Error::Unsupported)?;
                let add = match op {
                    ArmInstruction::SingleTransfer { address, .. } => address.add,
                    ArmInstruction::HalfwordTransfer { address, .. } => address.add,
                    _ => return Err(Error::Unsupported),
                };
                if (add && address < base) || (!add && address > base) {
                    return Err(Error::Overflow);
                }
                Ok(address)
            }
            Self::Thumb(ThumbInstruction::PcRelativeLoad { offset, .. }) => {
                (pc.checked_add(4).ok_or(Error::Overflow)? & !3)
                    .checked_add(u32::from(*offset))
                    .ok_or(Error::Overflow)
            }
            _ => Err(Error::Unsupported),
        }
    }

    fn resolve(
        self,
        at: AnalysisPoint,
        memory: MemoryLocation,
        kind: AccessKind,
        read: impl Fn(RegisterLocation) -> Option<u32>,
    ) -> Result<Transfer, Error> {
        use MemoryAddress::*;
        let MemoryWidth::Known(len) = memory.width else {
            return Err(Error::Unsupported);
        };
        let width = u32::from(len);
        let start = match memory.address {
            Literal(_) => self.literal(at.location)?,
            Stack => {
                let sp = input(at.register_location(Register::SP), read)?;
                return block(
                    sp,
                    if kind == AccessKind::Write {
                        BlockAddressing::DecrementBefore
                    } else {
                        BlockAddressing::IncrementAfter
                    },
                    width,
                );
            }
            ArmBlock { base, addressing } => return block(input(base, read)?, addressing, width),
            ArmMode2 { .. }
            | ArmMode3 { .. }
            | ThumbRegisterOffset { .. }
            | ThumbImmediateOffset { .. } => scalar_address(memory.address, Rule::Arm7(at), read)?,
            Coprocessor { .. } => return Err(Error::Unsupported),
        };
        // ARMv4T LDR pc needs an aligned address. A word load into any
        // other register can rotate the aligned word. A word store
        // ignores the low address bits for storage.
        let rotates = kind == AccessKind::Read && width == 4;
        let loads_pc = matches!(
            self,
            Self::Arm(ArmInstruction::SingleTransfer {
                load: true,
                register: Register::PC,
                ..
            })
        );
        let address = match width {
            1 | 2 => start,
            4 if loads_pc => start,
            4 => start & !3,
            _ => return Err(Error::Unsupported),
        };
        Ok(Transfer {
            effective_address: start,
            bytes: alignment::check(address, width, width)?,
            rotate_right_bits: if rotates { 8 * (start & 3) as u8 } else { 0 },
        })
    }
}

fn block(base: u32, addressing: BlockAddressing, width: u32) -> Result<Transfer, Error> {
    use BlockAddressing::*;
    if width == 0 || !width.is_multiple_of(4) {
        return Err(Error::Unsupported);
    }
    let start = match addressing {
        IncrementAfter => Some(base),
        IncrementBefore => base.checked_add(4),
        DecrementAfter => base.checked_sub(width - 4),
        DecrementBefore => base.checked_sub(width),
    }
    .ok_or(Error::Overflow)?;
    Ok(Transfer {
        effective_address: start,
        bytes: alignment::check(start, width, 4)?,
        rotate_right_bits: 0,
    })
}

fn resolve(
    op: Instruction<'_>,
    at: AnalysisPoint,
    accesses: &[LocationAccess<Location>],
    read: impl Fn(RegisterLocation) -> Option<u32>,
) -> Vec<Operand> {
    accesses
        .iter()
        .filter_map(|source| {
            let Location::Memory(m) = source.location else {
                return None;
            };
            Some(Operand {
                source: source.clone(),
                transfer: op.resolve(at, m, source.kind, &read),
            })
        })
        .collect()
}

macro_rules! profile {
    ($cpu:ty, $op:ty, $variant:ident, $name:ident) => {
        /// Inspect a placed instruction with pre-instruction register
        /// values. A placement or state error rejects the instruction.
        /// The list is empty only if there are no memory effects.
        pub fn $name(
            op: &$op,
            at: AnalysisPoint,
            read: impl Fn(RegisterLocation) -> Option<u32>,
        ) -> Result<Vec<Operand>, Error> {
            <$cpu>::encode_one(op, &at.location).map_err(|_| Error::Instruction)?;
            let facts = <$cpu>::semantics(op, &at).map_err(|_| Error::Instruction)?;
            Ok(resolve(
                Instruction::$variant(op),
                at,
                &facts.location_accesses,
                read,
            ))
        }

        impl RegisterAnalysis<$cpu> {
            /// Effective addresses, storage bytes and word rotations at
            /// this graph index. Returns None for an absent instruction.
            pub fn arm7_memory_operands(&self, index: usize) -> Option<Vec<Operand>> {
                let item = self.graph().facts().instructions().get(index)?;
                let op = Instruction::$variant(self.retained_instruction(index)?);
                Some(resolve(
                    op,
                    item.point,
                    &item.semantics.location_accesses,
                    |r| self.before(index, &Location::Register(r))?.constant,
                ))
            }
        }

        impl MemoryProfile for $cpu {
            fn operands(
                a: &RegisterAnalysis<Self>,
                index: usize,
            ) -> Option<Vec<super::Operand<'_, Location>>> {
                let item = a.graph().facts().instructions().get(index)?;
                let op = Instruction::$variant(a.retained_instruction(index)?);
                let read = |r| a.before(index, &Location::Register(r))?.constant;
                Some(super::collect(
                    &item.semantics.location_accesses,
                    |source| {
                        let Location::Memory(m) = source.location else {
                            return None;
                        };
                        Some(
                            op.resolve(item.point, m, source.kind, read)
                                .map(|t| (t.bytes, None)),
                        )
                    },
                ))
            }
        }
    };
}

profile!(Arm7TdmiArm, ArmInstruction, Arm, arm_operands);
profile!(Arm7TdmiThumb, ThumbInstruction, Thumb, thumb_operands);
