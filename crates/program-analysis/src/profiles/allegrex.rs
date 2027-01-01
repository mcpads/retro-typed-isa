//! Register arithmetic from the Sony ALLEGREX Instruction Manual, integer
//! instructions and branch delay slots. The consumer supplies entry facts.
//! No memory or coprocessor contents are inferred.
use crate::{RegisterProfile, RegisterValue};
use ::allegrex::{
    Allegrex, AnalysisPoint, BitFieldOperation, ByteTransformOperation as Transform,
    ConditionalMoveCondition, GeneralRegister as R, ImmediateArithmeticOperation as Imm,
    Instruction as I, Location as L,
    Location::{GeneralRegister as G, SpecialRegister as S},
    LogicalImmediateOperation as Logic, MultiplyDivideOperation as Product, ShiftOperation,
    SpecialRegister::{Hi, Lo},
    ThreeRegisterOperation as Op,
};
use RegisterValue::{Constant, Unknown};

fn shift(value: RegisterValue<L>, op: ShiftOperation, amount: u8) -> RegisterValue<L> {
    match op {
        ShiftOperation::LeftLogical => value.left(amount),
        ShiftOperation::RightLogical => value.right(amount),
        ShiftOperation::RightArithmetic => value.arithmetic_right(amount),
        ShiftOperation::RotateRight => value.rotate_right(amount),
    }
}

impl RegisterProfile for Allegrex {
    inline_encoding!();

    const RETAIN_INSTRUCTIONS: bool = true;

    fn tracks(l: &L) -> bool {
        matches!(l, G(_) | S(_))
    }

    fn initial(l: &L) -> Option<u32> {
        (*l == G(R::ZERO)).then_some(0)
    }

    fn entry_base(l: &L) -> bool {
        matches!(*l, G(r) if r != R::ZERO)
    }

    fn slot(i: &I, _: &AnalysisPoint) -> bool {
        // The graph checks ordinary fallthrough whenever the slot executes.
        // Keep this policy within the scalar integer subset.
        matches!(
            i,
            I::Nop
                | I::ThreeRegister { .. }
                | I::ImmediateArithmetic { .. }
                | I::LogicalImmediate { .. }
                | I::LoadUpperImmediate { .. }
                | I::ShiftImmediate { .. }
                | I::ShiftVariable { .. }
                | I::MultiplyDivide { .. }
                | I::MoveFromSpecial { .. }
                | I::MoveToSpecial { .. }
                | I::ConditionalMove { .. }
                | I::ByteTransform { .. }
                | I::BitField { .. }
                | I::Memory { .. }
        )
    }

    fn constant(
        i: &I,
        at: &AnalysisPoint,
        dest: &L,
        read: impl Fn(&L) -> Option<u32>,
    ) -> Option<u32> {
        Self::value(i, at, dest, |l| read(l).into()).constant()
    }

    fn result_mask(
        i: &I,
        _: &AnalysisPoint,
        _: &L,
        read: impl Fn(&L) -> Option<u32>,
    ) -> Option<u32> {
        match *i {
            I::LogicalImmediate {
                operation: Logic::And,
                immediate,
                ..
            } => Some(u32::from(immediate)),
            I::ThreeRegister {
                operation: Op::And,
                left,
                right,
                ..
            } => read(&G(left)).or_else(|| read(&G(right))),
            _ => None,
        }
    }

    fn value(
        i: &I,
        at: &AnalysisPoint,
        dest: &L,
        read: impl Fn(&L) -> RegisterValue<L>,
    ) -> RegisterValue<L> {
        let reg = |r| {
            if r == R::ZERO {
                Constant(0)
            } else {
                read(&G(r))
            }
        };
        match *i {
            I::ByteTransform {
                operation, source, ..
            } => match operation {
                Transform::SignExtendByte => reg(source).signed_byte(),
                Transform::SignExtendHalfword => reg(source).signed_halfword(),
                _ => Unknown,
            },
            I::ConditionalMove {
                condition: ConditionalMoveCondition::Zero,
                condition_register: R::ZERO,
                source,
                ..
            } => reg(source),
            I::ThreeRegister {
                operation,
                left,
                right,
                ..
            } => {
                let (a, b) = (reg(left), reg(right));
                match (operation, a, b) {
                    (Op::AddUnsigned, _, _) => a.plus(b),
                    (Op::SubtractUnsigned, _, Constant(n)) => a.add_signed(n.wrapping_neg() as i32),
                    (Op::And, x, y) => x.and(y),
                    (Op::Or, x, Constant(0)) | (Op::Or, Constant(0), x) => x,
                    (Op::Or, Constant(x), Constant(y)) => Constant(x | y),
                    (Op::SetLessThanUnsigned, Constant(x), Constant(y)) => {
                        Constant(u32::from(x < y))
                    }
                    _ => Unknown,
                }
            }
            I::ImmediateArithmetic {
                operation: Imm::AddUnsigned,
                source,
                immediate,
                ..
            } => reg(source).add_signed(i32::from(immediate)),
            I::LogicalImmediate {
                operation,
                source,
                immediate,
                ..
            } => {
                let n = u32::from(immediate);
                match operation {
                    Logic::And => reg(source).masked(n),
                    Logic::Or | Logic::ExclusiveOr if n == 0 => reg(source),
                    Logic::Or => reg(source).constant().map(|x| x | n).into(),
                    Logic::ExclusiveOr => reg(source).constant().map(|x| x ^ n).into(),
                }
            }
            I::LoadUpperImmediate { immediate, .. } => Constant(u32::from(immediate) << 16),
            I::ShiftImmediate {
                operation,
                source,
                amount,
                ..
            } => shift(reg(source), operation, amount),
            I::ShiftVariable {
                operation,
                source,
                amount_register,
                ..
            } => {
                let Constant(n) = reg(amount_register) else {
                    return Unknown;
                };
                shift(reg(source), operation, (n & 31) as u8)
            }
            I::BitField {
                operation,
                destination,
                source,
                position,
                size,
            } => {
                // MIPS32 Vol II, EXT and INS. Both use the old source,
                // including when it also supplies the retained bits.
                if size == 0 || u16::from(position) + u16::from(size) > 32 {
                    return Unknown;
                }
                if size == 32 {
                    return reg(source);
                }
                let mask = (1u32 << size) - 1;
                match operation {
                    BitFieldOperation::Extract => reg(source).right(position).masked(mask),
                    BitFieldOperation::Insert => {
                        let (Constant(old), Constant(new)) = (reg(destination), reg(source)) else {
                            return Unknown;
                        };
                        Constant((old & !(mask << position)) | ((new & mask) << position))
                    }
                }
            }
            I::MultiplyDivide {
                operation,
                left,
                right,
            } => {
                let (Constant(x), Constant(y)) = (reg(left), reg(right)) else {
                    return Unknown;
                };
                let bits = match operation {
                    Product::Multiply => super::word_product(x, y, true),
                    Product::MultiplyUnsigned => super::word_product(x, y, false),
                    _ => return Unknown,
                };
                match *dest {
                    S(Lo) => Constant(bits as u32),
                    S(Hi) => Constant((bits >> 32) as u32),
                    _ => Unknown,
                }
            }
            I::MoveFromSpecial { source, .. } => read(&S(source)),
            I::MoveToSpecial { source, .. } => reg(source),
            I::Jump { link: true, .. }
            | I::JumpRegister { link: Some(_), .. }
            | I::SignBranch { link: true, .. } => Constant(at.location.wrapping_add(8)),
            _ => Unknown,
        }
    }
}
