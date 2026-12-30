//! NEC U10082E §§2.2.4 and 5.3. Bcond and SETF share the low
//! condition field. LDSR writes the architectural CY, OV, S, Z order.
use super::{
    Guard,
    alu::{C, S, V, Z, arithmetic, logical},
    status::{bit, matching, status},
};
use ::v810::{
    Condition, ImmediateOperation as Imm, Instruction as I, Location as L,
    LogicalImmediateOperation as Logic, PswField, Register as R, RegisterOperation as Op,
    ShiftOperation as Shift, SystemRegister, V810,
};
use typed_isa_core::ProfileSemantics;

const BITS: [(L, u8); 4] = [
    (L::Psw(PswField::Sign), S),
    (L::Psw(PswField::Zero), Z),
    (L::Psw(PswField::Carry), C),
    (L::Psw(PswField::Overflow), V),
];

fn test(condition: Condition, flags: u8) -> bool {
    use Condition::*;
    let (s, z, c, v) = (
        flags & S != 0,
        flags & Z != 0,
        flags & C != 0,
        flags & V != 0,
    );
    match condition {
        Overflow => v,
        CarryOrLower => c,
        ZeroOrEqual => z,
        NotHigher => c || z,
        Negative => s,
        Always => true,
        LessThan => s != v,
        LessOrEqual => z || s != v,
        NoOverflow => !v,
        NoCarryOrNotLower => !c,
        NotZeroOrNotEqual => !z,
        Higher => !c && !z,
        Positive => !s,
        Never => false,
        GreaterOrEqual => s == v,
        GreaterThan => !z && s == v,
    }
}

fn psw(value: u32) -> u8 {
    let raw = value as u8;
    (raw & 3) << 2 | (raw & 12) >> 2
}

fn shift_flags(op: Shift, x: u32, count: u32) -> u8 {
    let n = count & 31;
    let value = match op {
        Shift::Left => x << n,
        Shift::Right => x >> n,
        Shift::RightArithmetic => ((x as i32) >> n) as u32,
    };
    let bit = n != 0
        && match op {
            Shift::Left => (x >> (32 - n)) & 1 != 0,
            _ => x & (1 << (n - 1)) != 0,
        };
    logical(u32::MAX, value).flags & (S | Z) | if bit { C } else { 0 }
}

fn value(r: R, read: impl Fn(&L) -> Option<u32>) -> Option<u32> {
    if r == R::ZERO {
        Some(0)
    } else {
        read(&L::Register(r))
    }
}

fn produced(ins: &I, flags: u8, read: impl Fn(&L) -> Option<u32>) -> Option<u8> {
    let reg = |r| value(r, &read);
    let calc = |a, b, sub| arithmetic(u32::MAX, a, b, sub, false).flags & (S | Z | C | V);
    let logic = |value| logical(u32::MAX, value).flags & (S | Z) | (flags & C);
    Some(match *ins {
        I::LoadSystemRegister {
            source,
            destination: SystemRegister::Psw,
        } => psw(reg(source)?),
        I::Register {
            operation,
            source,
            destination,
        } => {
            let x = || reg(destination);
            let y = || reg(source);
            match operation {
                Op::Subtract | Op::Compare if source == destination => Z,
                Op::Subtract | Op::Compare => calc(x()?, y()?, true),
                Op::Add => calc(x()?, y()?, false),
                Op::Xor if source == destination => logic(0),
                Op::Xor => logic(x()? ^ y()?),
                Op::Not => logic(!y()?),
                Op::And if x() == Some(0) || y() == Some(0) => logic(0),
                Op::And => logic(x()? & y()?),
                Op::Or => logic(x()? | y()?),
                Op::ShiftLeft => shift_flags(Shift::Left, x()?, y()?),
                Op::ShiftRight => shift_flags(Shift::Right, x()?, y()?),
                Op::ShiftRightArithmetic => shift_flags(Shift::RightArithmetic, x()?, y()?),
                _ => return None,
            }
        }
        I::Immediate {
            operation,
            immediate,
            destination,
        } if operation != Imm::Move => calc(
            reg(destination)?,
            i32::from(immediate) as u32,
            operation == Imm::Compare,
        ),
        I::AddImmediate {
            source, immediate, ..
        } => calc(reg(source)?, i32::from(immediate) as u32, false),
        I::LogicalImmediate {
            operation,
            source,
            immediate,
            ..
        } => {
            let n = u32::from(immediate);
            logic(match operation {
                Logic::And if n == 0 => 0,
                Logic::And => reg(source)? & n,
                Logic::Or => reg(source)? | n,
                Logic::Xor => reg(source)? ^ n,
                Logic::MoveHigh => return None,
            })
        }
        I::ShiftImmediate {
            operation,
            amount,
            destination,
        } => shift_flags(operation, reg(destination)?, u32::from(amount)),
        _ => return None,
    })
}

impl Guard for V810 {
    fn fits_value(l: &L, n: u32) -> bool {
        match *l {
            L::Register(R::ZERO) => n == 0,
            L::Psw(_) => n <= 1,
            _ => true,
        }
    }

    fn flag_value(flags: u8, l: &L) -> Option<u32> {
        bit(&BITS, flags, l)
    }

    fn taken(ins: &I, flags: u8) -> Option<bool> {
        let I::Branch { condition, .. } = ins else {
            return None;
        };
        Some(test(*condition, flags))
    }

    fn next_flags(
        ins: &I,
        at: &u32,
        facts: &ProfileSemantics<Self>,
        flags: u8,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> u32 {
        if let Some(next) = produced(ins, flags, read) {
            return 1 << next;
        }
        match ins {
            I::Register {
                operation: Op::And | Op::Or | Op::Xor | Op::Not,
                ..
            }
            | I::LogicalImmediate {
                operation: Logic::Or | Logic::Xor,
                ..
            } => matching(Self::ENTRY, C | V, flags & C),
            // ANDI's zero-extended mask always clears the sign bit.
            I::LogicalImmediate {
                operation: Logic::And,
                ..
            } => matching(Self::ENTRY, C | V | S, flags & C),
            // The count alone can establish both CY and OV, even when
            // the shifted word itself is unavailable.
            I::Register {
                operation: Op::ShiftLeft | Op::ShiftRight | Op::ShiftRightArithmetic,
                source,
                ..
            } => {
                let zero = value(*source, read).is_some_and(|n| n & 31 == 0);
                matching(Self::ENTRY, if zero { V | C } else { V }, 0)
            }
            I::ShiftImmediate { amount, .. } => {
                matching(Self::ENTRY, if *amount == 0 { V | C } else { V }, 0)
            }
            _ => status::<Self>(ins, at, facts, flags, read, &BITS),
        }
    }

    fn written(
        ins: &I,
        at: &u32,
        facts: &ProfileSemantics<Self>,
        flags: u8,
        l: &L,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> Option<u32> {
        match *ins {
            I::SetFlag {
                condition,
                destination,
            }
            | I::SetFlagWithBit4 {
                condition,
                destination,
            } if destination != R::ZERO && *l == L::Register(destination) => {
                Some(test(condition, flags).into())
            }
            _ => crate::written_constant::<Self>(ins, at, facts, l, read),
        }
    }
}

#[cfg(kani)]
mod proofs;
