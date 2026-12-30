//! CPU900H-47–52, -61/62, -70, -83, -113, -115/116, -136/137,
//! -146/147 and -152/153. The logical P/V flag covers the whole byte
//! or word. It is undefined for a long even when the data is known.
use super::{C, L, R, S, V, View, Z};
use crate::guarded::alu::{ResultBits, arithmetic, logical};
use ::tlcs900h::{ArithmeticOperation as Alu, CurrentBank, OperandSize, RegisterOperation};

pub(super) struct Result {
    pub dest: View,
    pub value: u32,
    pub states: u32,
}

pub(super) fn logic_states(mask: u32, value: u32) -> u32 {
    let result = logical(mask, value);
    let sz = result.flags & (S | Z);
    if mask == u32::MAX {
        (1 << sz) | (1 << (sz | V))
    } else {
        let even = result.value.count_ones() % 2 == 0;
        1 << (sz | u8::from(even))
    }
}

pub(super) fn evaluate(
    op: RegisterOperation,
    bank: CurrentBank,
    flags: u8,
    read: &impl Fn(&L) -> Option<u32>,
) -> Option<Result> {
    let selected = View::selected(bank, op.register, op.size)?;
    let mask = selected.mask();
    let get = |view: View| view.read(read);
    let arith = |dest, result: ResultBits| {
        Some(Result {
            dest,
            value: result.value,
            states: 1 << (result.flags & (S | Z | C | V)),
        })
    };
    let (dest, operation, rhs) = match op.instruction {
        R::ArithmeticImmediate { operation, value } => (selected, operation, value),
        R::CompareSmallImmediate(n) => (selected, Alu::Compare, u32::from(n)),
        R::ArithmeticCurrent { operation, other } => {
            // The prefix names the right argument, the second byte names R.
            let dest = View::current(bank, other, op.size)?;
            (dest, operation, get(selected)?)
        }
        R::Negate => return arith(selected, arithmetic(mask, 0, get(selected)?, true, false)),
        R::Increment(n) | R::Decrement(n) if op.size == OperandSize::Byte => {
            let mut result = arithmetic(
                mask,
                get(selected)?,
                n.into(),
                matches!(op.instruction, R::Decrement(_)),
                false,
            );
            result.flags = (result.flags & !C) | (flags & C);
            return arith(selected, result);
        }
        _ => return None,
    };
    let x = get(dest)?;
    let value = match operation {
        Alu::And => x & rhs,
        Alu::Or => x | rhs,
        Alu::Xor => x ^ rhs,
        _ => {
            let sub = matches!(operation, Alu::Subtract | Alu::SubtractCarry | Alu::Compare);
            let carry = matches!(operation, Alu::AddCarry | Alu::SubtractCarry) && flags & C != 0;
            return arith(dest, arithmetic(mask, x, rhs, sub, carry));
        }
    };
    Some(Result {
        dest,
        value,
        states: logic_states(mask, value),
    })
}
