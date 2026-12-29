//! DDI 0100I A7. Each Thumb data producer specifies its ARM expansion.
//! Read C before the instruction. The shift amount in an immediate LSR
//! or ASR with zero field is already decoded as 32.
use super::{Change, Effect, producer::shifted_carry};
use crate::profiles::arm::shift;
use arm7tdmi::{
    DataOperation as D, Flag, LowRegister, Register, ShiftKind, ThumbAddOperand,
    ThumbAluOperation as Op, ThumbHighOperation, ThumbImmediateOperation as Imm,
    ThumbInstruction as I,
};

fn shifted(source: Option<u32>, kind: ShiftKind, amount: u8) -> (Option<u32>, Effect) {
    let word = shift(source.into(), kind, amount).constant();
    let effect = Effect {
        n: word.map_or(Change::Unknown, |x| Change::Set(x >> 31 != 0)),
        z: word.map_or(Change::Unknown, |x| Change::Set(x == 0)),
        c: shifted_carry(source, kind, amount),
        v: Change::Keep,
    };
    (word, effect)
}

// A missing data source never supplies a made-up result. Even in that
// case a zero shift preserves carry and a logical operation preserves V.
fn result(
    i: I,
    carry: bool,
    read: impl Fn(Register) -> Option<u32>,
    writes: impl Fn(Flag) -> bool,
) -> Option<(Option<u32>, Effect)> {
    let low = |r: LowRegister| read(r.as_register());
    let (op, a, b) = match i {
        I::ShiftImmediate {
            kind,
            source,
            amount,
            ..
        } => return Some(shifted(low(source), kind, amount)),
        I::AddSubtract {
            subtract,
            source,
            operand,
            ..
        } => {
            let rhs = match operand {
                ThumbAddOperand::Immediate(n) => u32::from(n),
                ThumbAddOperand::Register(r) => low(r)?,
            };
            (
                if subtract { D::Subtract } else { D::Add },
                low(source)?,
                rhs,
            )
        }
        I::Immediate {
            operation,
            register,
            immediate,
        } => {
            let (op, a) = match operation {
                Imm::Move => (D::Move, 0),
                Imm::Compare => (D::Compare, low(register)?),
                Imm::Add => (D::Add, low(register)?),
                Imm::Subtract => (D::Subtract, low(register)?),
            };
            (op, a, u32::from(immediate))
        }
        I::HighRegister {
            operation: ThumbHighOperation::Compare,
            destination,
            source,
        } if source != Register::PC => (D::Compare, read(destination)?, read(source)?),
        I::Alu {
            operation,
            destination,
            source,
        } => {
            let b = low(source)?;
            let op = match operation {
                Op::LogicalShiftLeft
                | Op::LogicalShiftRight
                | Op::ArithmeticShiftRight
                | Op::RotateRight => {
                    let kind = match operation {
                        Op::LogicalShiftLeft => ShiftKind::LogicalLeft,
                        Op::LogicalShiftRight => ShiftKind::LogicalRight,
                        Op::ArithmeticShiftRight => ShiftKind::ArithmeticRight,
                        _ => ShiftKind::RotateRight,
                    };
                    return Some(shifted(low(destination), kind, b as u8));
                }
                Op::Multiply => {
                    let word = low(destination)?.wrapping_mul(b);
                    return Some((
                        Some(word),
                        Effect {
                            n: Change::Set(word >> 31 != 0),
                            z: Change::Set(word == 0),
                            ..Effect::fallback(writes)
                        },
                    ));
                }
                Op::Negate => D::ReverseSubtract,
                Op::And => D::And,
                Op::ExclusiveOr => D::ExclusiveOr,
                Op::AddWithCarry => D::AddWithCarry,
                Op::SubtractWithCarry => D::SubtractWithCarry,
                Op::Test => D::Test,
                Op::Compare => D::Compare,
                Op::CompareNegative => D::CompareNegative,
                Op::Or => D::Or,
                Op::BitClear => D::BitClear,
                Op::MoveNot => D::MoveNot,
            };
            match operation {
                Op::Negate => (op, b, 0),
                Op::MoveNot => (op, 0, b),
                _ => (op, low(destination)?, b),
            }
        }
        _ => return None,
    };
    let (word, effect) = Effect::alu(op, a, b, carry, Change::Keep);
    Some((Some(word), effect))
}

pub(crate) fn flags(
    op: Option<I>,
    nzcv: u8,
    read: impl Fn(Register) -> Option<u32>,
    writes: impl Fn(Flag) -> bool,
) -> u16 {
    op.and_then(|i| result(i, nzcv & 2 != 0, read, &writes))
        .map_or_else(|| Effect::fallback(writes), |(_, e)| e)
        .apply(1 << nzcv)
}

// The caller has already established an actual register write. Tests and
// compares have no destination, even though they produce internal words.
pub(crate) fn word(i: I, nzcv: u8, read: impl Fn(Register) -> Option<u32>) -> Option<u32> {
    result(i, nzcv & 2 != 0, read, |_| false)?.0
}
