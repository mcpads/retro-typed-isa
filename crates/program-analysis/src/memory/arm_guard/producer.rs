//! ARM DDI 0100I A4 data processing and A5.1. Separate the carry
//! produced by the shifter from the C consumed by arithmetic.
use super::{Change, Effect};
use crate::profiles::arm::{rrx, shifted_operand};
use arm7tdmi::{ArmInstruction, DataOperation, ImmediateShift, Operand2, Register, ShiftKind};

pub(super) fn shifted_carry(source: Option<u32>, kind: ShiftKind, amount: u8) -> Change {
    use ShiftKind::*;
    if amount == 0 {
        return Change::Keep;
    }
    // Last bit shifted out of Rm. A nonzero rotate by a multiple of 32
    // emits bit 31, while register count zero preserves the old carry.
    let bit = match kind {
        LogicalLeft | LogicalRight if amount > 32 => return Change::Set(false),
        LogicalLeft => 32 - amount,
        LogicalRight => amount - 1,
        ArithmeticRight => (amount - 1).min(31),
        RotateRight => (amount - 1) & 31,
    };
    source.map_or(Change::Unknown, |x| Change::Set(x & (1 << bit) != 0))
}

// The only operand whose value depends on incoming C is RRX.
fn operand(second: Operand2, reg: impl Fn(Register) -> Option<u32>) -> Option<([u32; 2], Change)> {
    let carry = match second {
        Operand2::Immediate(i) if i.rotate_right() == 0 => Change::Keep,
        Operand2::Immediate(i) => Change::Set(i.resolved_value() >> 31 != 0),
        Operand2::Register { register, shift } => {
            let source = reg(register);
            let (kind, amount) = match shift {
                ImmediateShift::LogicalLeft(n) => (ShiftKind::LogicalLeft, n),
                ImmediateShift::LogicalRight(n) => (ShiftKind::LogicalRight, n),
                ImmediateShift::ArithmeticRight(n) => (ShiftKind::ArithmeticRight, n),
                ImmediateShift::RotateRight(n) => (ShiftKind::RotateRight, n),
                ImmediateShift::RotateRightExtended => {
                    let x = source?;
                    return Some(([rrx(x, false), rrx(x, true)], Change::Set(x & 1 != 0)));
                }
            };
            shifted_carry(source, kind, amount)
        }
        Operand2::RegisterShift {
            register,
            kind,
            amount,
        } => shifted_carry(reg(register), kind, reg(amount)? as u8),
    };
    let value = shifted_operand(second, |r| reg(r).into()).constant()?;
    Some(([value; 2], carry))
}

impl Effect {
    fn sum(a: u32, b: u32, carry: bool) -> (u32, Self) {
        let (partial, high) = a.overflowing_add(b);
        let (word, extra) = partial.overflowing_add(u32::from(carry));
        // Only equal-sign addends can overflow. The low bit input
        // participates in the final sign, including at INT_MAX.
        let changed = (word ^ a) & (word ^ b);
        (
            word,
            Self {
                n: Change::Set(word >> 31 != 0),
                z: Change::Set(word == 0),
                c: Change::Set(high || extra),
                v: Change::Set(changed >> 31 != 0),
            },
        )
    }

    pub(super) fn data(
        i: ArmInstruction,
        read: impl Fn(Register) -> Option<u32>,
    ) -> Option<[Self; 2]> {
        let ArmInstruction::DataProcessing {
            operation,
            set_flags,
            ..
        } = i
        else {
            return None;
        };
        if !operation.is_test() && !set_flags {
            return None;
        }
        Some(Self::results(i, read)?.map(|(_, effect)| effect))
    }

    // One ALU result and its candidate flags for each possible incoming
    // C. Only a flag-setting producer commits the latter. Tests have no
    // register destination even though they compute an arithmetic result.
    pub(super) fn results(
        i: ArmInstruction,
        read: impl Fn(Register) -> Option<u32>,
    ) -> Option<[(u32, Self); 2]> {
        let ArmInstruction::DataProcessing {
            operation,
            destination,
            first,
            second,
            ..
        } = i
        else {
            return None;
        };
        // S and Rd=PC can restore the SPSR. The PC as a source depends
        // on the instruction and shift form.
        if !operation.is_test() && destination == Register::PC {
            return None;
        }
        let reg = |r| if r == Register::PC { None } else { read(r) };
        let ([clear, set], shifter) = operand(second, reg)?;
        let a = if operation.ignores_first_register() {
            0
        } else {
            reg(first)?
        };
        let result = |b, carry| Self::alu(operation, a, b, carry, shifter);
        Some([result(clear, false), result(set, true)])
    }

    // Thumb uses the same arithmetic and logical flags as its ARM expansions.
    pub(super) fn alu(
        operation: DataOperation,
        a: u32,
        b: u32,
        carry: bool,
        shifter: Change,
    ) -> (u32, Self) {
        use DataOperation::*;
        let logical = |word: u32| {
            (
                word,
                Self {
                    n: Change::Set(word >> 31 != 0),
                    z: Change::Set(word == 0),
                    c: shifter,
                    v: Change::Keep,
                },
            )
        };
        match operation {
            Compare | Subtract => Self::sum(a, !b, true),
            ReverseSubtract => Self::sum(b, !a, true),
            CompareNegative | Add => Self::sum(a, b, false),
            AddWithCarry => Self::sum(a, b, carry),
            SubtractWithCarry => Self::sum(a, !b, carry),
            ReverseSubtractWithCarry => Self::sum(b, !a, carry),
            And | Test => logical(a & b),
            ExclusiveOr | TestEquivalence => logical(a ^ b),
            Or => logical(a | b),
            Move => logical(b),
            BitClear => logical(a & !b),
            MoveNot => logical(!b),
        }
    }
}
