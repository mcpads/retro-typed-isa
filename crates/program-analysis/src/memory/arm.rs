//! Pre-v6 ARM data operands, including conditional effects. The effective
//! address can differ from the word actually accessed. See [ARM DDI 0100I](https://documentation-service.arm.com/static/5f8dacc8f86e16515cdb865a),
//! sections A2.8, A4, A5 and A7. Assumes normal completion in ARMv4T and ARMv5TE.
//! Device mapping, predicate evaluation and IRQ conventions belong to the caller.
use super::{Error, MemoryProfile};
use crate::{
    ByteSpan, RegisterAnalysis,
    alignment::{
        self, Access,
        arm::{Rule, input, scalar_address_with_carry},
    },
};
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiArm, Arm7TdmiThumb, ArmInstruction, BlockAddressing, Location,
    MemoryAddress, MemoryLocation, MemoryWidth, Register, RegisterLocation, ThumbInstruction,
};
use typed_isa_core::{AccessKind, LocationAccess, StaticSemantics, TypedIsa};

mod words;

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
    #[cfg(feature = "arm946e-s")]
    Doubleword {
        add: bool,
    },
    #[cfg(feature = "arm946e-s")]
    Extension,
}

impl<'a> Instruction<'a> {
    #[cfg(feature = "arm946e-s")]
    fn arm946(op: &'a arm946e_s::ArmInstruction) -> Self {
        use arm946e_s::ArmInstruction::*;
        match op {
            Armv4T(shared) => Self::Arm(shared),
            DoublewordTransfer { address, .. } => Self::Doubleword { add: address.add },
            _ => Self::Extension,
        }
    }

    #[cfg(feature = "arm946e-s")]
    fn thumb946(op: &'a arm946e_s::ThumbInstruction) -> Self {
        match op {
            arm946e_s::ThumbInstruction::Armv4T(shared) => Self::Thumb(shared),
            _ => Self::Extension,
        }
    }

    // Literal facts name the actual bytes. Preserve the original offset
    // for rotation and reject wrap in either PC bias or displacement.
    fn literal(self, pc: u32, storage: u32) -> Result<u32, Error> {
        let arm_pc = || pc.checked_add(8).ok_or(Error::Overflow);
        let (base, address, add) = match self {
            Self::Arm(op) => {
                let address = op.pc_relative_address(pc).ok_or(Error::Unsupported)?;
                let add = match op {
                    ArmInstruction::SingleTransfer { address, .. } => address.add,
                    ArmInstruction::HalfwordTransfer { address, .. } => address.add,
                    _ => return Err(Error::Unsupported),
                };
                (arm_pc()?, address, add)
            }
            Self::Thumb(ThumbInstruction::PcRelativeLoad { .. }) => (
                pc.checked_add(4).ok_or(Error::Overflow)? & !3,
                storage,
                true,
            ),
            #[cfg(feature = "arm946e-s")]
            Self::Doubleword { add } => (arm_pc()?, storage, add),
            _ => return Err(Error::Unsupported),
        };
        if (add && address < base) || (!add && address > base) {
            return Err(Error::Overflow);
        }
        Ok(address)
    }

    fn resolve(
        self,
        at: AnalysisPoint,
        memory: MemoryLocation,
        kind: AccessKind,
        read: impl Fn(RegisterLocation) -> Option<u32>,
    ) -> Result<Transfer, Error> {
        self.resolve_with_carry(at, memory, kind, read, || None)
    }

    fn resolve_with_carry(
        self,
        at: AnalysisPoint,
        memory: MemoryLocation,
        kind: AccessKind,
        read: impl Fn(RegisterLocation) -> Option<u32>,
        carry: impl FnOnce() -> Option<bool>,
    ) -> Result<Transfer, Error> {
        use MemoryAddress::*;
        let MemoryWidth::Known(len) = memory.width else {
            return Err(Error::Unsupported);
        };
        let width = u32::from(len);
        let start = match memory.address {
            Literal(storage) => self.literal(at.location, storage)?,
            // A bare legacy Stack lacks a bank and an addressing mode.
            Stack => return Err(Error::Unsupported),
            ArmBlock { base, addressing } => return block(input(base, read)?, addressing, width),
            ArmMode2 { .. }
            | ArmMode3 { .. }
            | ThumbRegisterOffset { .. }
            | ThumbImmediateOffset { .. } => {
                scalar_address_with_carry(memory.address, Rule::Transfer(at), read, carry)?
            }
            Coprocessor { .. } => return Err(Error::Unsupported),
        };
        // Pre-v6 LDR pc needs an aligned address. A word load into any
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
            #[cfg(feature = "arm946e-s")]
            8 if matches!(self, Self::Doubleword { .. }) => start,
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
    let delta = addressing
        .first_byte_offset(width)
        .ok_or(Error::Unsupported)?;
    let start = base.checked_add_signed(delta).ok_or(Error::Overflow)?;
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
    ($cpu:ty, $op:ty, $variant:ident, $name:ident, $method:ident, $block:ident, $graph_block:ident) => {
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

        /// Inspect the words of a placed register list. Invalid placement
        /// or state is an error. Other valid instructions yield None.
        pub fn $block(
            op: &$op,
            at: AnalysisPoint,
            read: impl Fn(RegisterLocation) -> Option<u32>,
        ) -> Result<Option<BlockTransfer>, Error> {
            let operands = $name(op, at, read)?;
            Ok(words::project(Instruction::$variant(op), at, operands))
        }

        impl RegisterAnalysis<$cpu> {
            /// Register-list words from the incoming graph state. Returns
            /// None for an absent index or an instruction without a list.
            pub fn $graph_block(&self, index: usize) -> Option<BlockTransfer> {
                let at = self.graph().facts().instructions().get(index)?.point;
                let op = Instruction::$variant(self.retained_instruction(index)?);
                words::project(op, at, self.$method(index)?)
            }

            /// Effective addresses, storage bytes and word rotations at
            /// this graph index. Returns None for an absent instruction.
            pub fn $method(&self, index: usize) -> Option<Vec<Operand>> {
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
            fn operands_with<'a>(
                a: &'a RegisterAnalysis<Self>,
                index: usize,
                read: impl Fn(&Self::Location) -> Option<u32> + Copy,
            ) -> Option<Vec<crate::memory::Operand<'a, Self::Location>>> {
                let item = a.graph().facts().instructions().get(index)?;
                let op = Instruction::$variant(a.retained_instruction(index)?);
                // Ask only for an RRX address. Ordinary register analyses
                // have no tracked C. A guarded assignment supplies 0 or 1.
                let carry = || match read(&Location::Flag(arm7tdmi::Flag::Carry)) {
                    Some(0) => Some(false),
                    Some(1) => Some(true),
                    _ => None,
                };
                let read = |r| read(&Location::Register(r));
                Some(crate::memory::collect(
                    &item.semantics.location_accesses,
                    |source| {
                        let Location::Memory(m) = source.location else {
                            return None;
                        };
                        Some(
                            op.resolve_with_carry(item.point, m, source.kind, read, carry)
                                .map(|t| (t.bytes, None)),
                        )
                    },
                ))
            }
        }
    };
}

/// ARM7TDMI effective addresses and actual storage on the executed path.
/// Supply banked register values before the instruction.
pub mod arm7 {
    pub(crate) use super::words::{register_words, stack_mask};
    use super::*;
    pub use super::{
        Operand, Transfer,
        words::{BlockTransfer, BlockWord},
    };
    profile!(
        Arm7TdmiArm,
        ArmInstruction,
        Arm,
        arm_operands,
        arm7_memory_operands,
        arm_block,
        arm7_block
    );
    profile!(
        Arm7TdmiThumb,
        ThumbInstruction,
        Thumb,
        thumb_operands,
        arm7_memory_operands,
        thumb_block,
        arm7_block
    );
}

/// ARM946E-S effective addresses on normal completion. Doublewords
/// require eight-byte alignment. Device-defined widths are unsupported.
#[cfg(feature = "arm946e-s")]
pub mod arm946 {
    use super::*;
    pub use super::{
        Operand, Transfer,
        words::{BlockTransfer, BlockWord},
    };
    use arm946e_s::{Arm946EsArm, Arm946EsThumb};
    profile!(
        Arm946EsArm,
        arm946e_s::ArmInstruction,
        arm946,
        arm_operands,
        arm946_memory_operands,
        arm_block,
        arm946_block
    );
    profile!(
        Arm946EsThumb,
        arm946e_s::ThumbInstruction,
        thumb946,
        thumb_operands,
        arm946_memory_operands,
        thumb_block,
        arm946_block
    );
}

#[cfg(kani)]
mod proofs;
