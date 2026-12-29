//! ARM DDI 0100I A4 LDM/STM, A5.4 and A7.1.27/.49/.50/.57.
//! Project the existing aggregate memory effect in ascending address order.
use super::{
    AnalysisPoint, ArmInstruction, BlockAddressing, ByteSpan, Error, Instruction, Location,
    MemoryAddress, MemoryLocation, Operand, Register, RegisterLocation, ThumbInstruction,
};
use arm7tdmi::{Condition, ProcessorMode};

/// A load writes this register. A store reads it. A PC word identifies
/// the register only, without assuming the value stored or the target.
/// The direction and occurrence come from [BlockTransfer::operand].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockWord {
    /// Physical register or an explicitly unknown current bank.
    pub register: RegisterLocation,
    /// Four inclusive bytes, or the failure of the whole operand.
    pub bytes: Result<ByteSpan, Error>,
}

/// One ARM or Thumb register list on the path where it executes.
/// The entries establish storage layout, without prescribing bus timing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockTransfer {
    /// Aggregate access, including its memory direction and occurrence.
    pub operand: Operand,
    /// Original ARM predicate. Thumb lists always execute.
    pub condition: Condition,
    /// Address register in the incoming mode, even on a User bank transfer.
    pub base: RegisterLocation,
    /// Addressing relative to the incoming base.
    pub addressing: BlockAddressing,
    /// Checked final address update when executed. Absent for no write-back
    /// and for a Thumb LDMIA that loads its base from memory. A failed
    /// transfer or a wrapping update cannot certify a new address.
    pub write_back: Option<Result<u32, Error>>,
    /// Selected data registers, from lowest to highest word address.
    pub words: Vec<BlockWord>,
}

// Frame identity uses these same offsets relative to its private stack.
pub(crate) fn register_words(mut mask: u16) -> impl Iterator<Item = (Register, u32)> {
    let mut offset = 0;
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let index = mask.trailing_zeros() as u8;
        mask &= mask - 1;
        let word = (Register::new(index).unwrap(), offset);
        offset += 4;
        Some(word)
    })
}

pub(crate) fn stack_mask(low: u8, extra: bool, high: Register) -> u16 {
    u16::from(low) | (u16::from(extra) << high.index())
}

// The write-back can overflow even when the entire span is valid.
fn updated(bytes: ByteSpan, addressing: BlockAddressing) -> Result<u32, Error> {
    use BlockAddressing::*;
    match addressing {
        IncrementAfter => bytes.last().checked_add(1),
        IncrementBefore => bytes.last().checked_sub(3),
        DecrementAfter => bytes.first().checked_sub(4),
        DecrementBefore => Some(bytes.first()),
    }
    .ok_or(Error::Overflow)
}

pub(super) fn project(
    op: Instruction<'_>,
    mut at: AnalysisPoint,
    operands: Vec<Operand>,
) -> Option<BlockTransfer> {
    let [operand] = operands.try_into().ok()?;
    let Location::Memory(MemoryLocation {
        address: MemoryAddress::ArmBlock { base, addressing },
        ..
    }) = operand.source.location
    else {
        return None;
    };
    let (mask, condition, update) = match op {
        Instruction::Arm(ArmInstruction::BlockTransfer {
            condition,
            load,
            registers,
            user_registers,
            write_back,
            ..
        }) => {
            let mask = registers.bits();
            // LDM with S and PC restores CPSR after loading current-mode
            // registers. The other S forms access the User bank.
            if *user_registers && !(*load && mask & 0x8000 != 0) {
                at.mode = ProcessorMode::User;
            }
            (mask, *condition, *write_back)
        }
        Instruction::Thumb(ThumbInstruction::Push { registers, link }) => (
            stack_mask(registers.bits(), *link, Register::LINK),
            Condition::Always,
            true,
        ),
        Instruction::Thumb(ThumbInstruction::Pop {
            registers,
            program_counter,
        }) => (
            stack_mask(registers.bits(), *program_counter, Register::PC),
            Condition::Always,
            true,
        ),
        Instruction::Thumb(ThumbInstruction::MultipleTransfer {
            registers,
            base,
            load,
        }) => (
            u16::from(registers.bits()),
            Condition::Always,
            !(*load && registers.bits() & (1 << base.index()) != 0),
        ),
        _ => return None,
    };
    let extent = operand.transfer.map(|t| t.bytes);
    let words = register_words(mask)
        .map(|(reg, offset)| BlockWord {
            register: at.register_location(reg),
            bytes: extent.map(|bytes| {
                // Offsets are bounded by the checked aggregate width.
                ByteSpan::new(bytes.first() + offset, 4).unwrap()
            }),
        })
        .collect();
    Some(BlockTransfer {
        operand,
        condition,
        base,
        addressing,
        write_back: update.then(|| extent.and_then(|bytes| updated(bytes, addressing))),
        words,
    })
}

#[cfg(kani)]
mod proofs;
