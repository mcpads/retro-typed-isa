//! NEC VR43xx U10504EJ7V0UM00, pp. 95, 128 and Chapter 16.
//! A known word denotes the entire sign-extended value of a 64-bit GPR.
//! An arbitrary GPR is not a symbolic 32-bit entry base.
use crate::RegisterProfile;
use ::vr4300::{
    AnalysisPoint, GeneralRegister as R, ImmediateArithmeticOperation as Imm, Instruction as I,
    Location as L, Location::GeneralRegister as G, LogicalImmediateOperation as Logic,
    ShiftOperation as Shift, ThreeRegisterOperation as Op, Vr4300Fr0, Vr4300Fr1,
};

pub(crate) fn extend(word: u32) -> u64 {
    i64::from(word as i32) as u64
}

pub(crate) fn project(bits: u64) -> Option<u32> {
    i32::try_from(bits as i64).ok().map(|word| word as u32)
}

// Word operations supply a sign-extended result. Doubleword operations
// can leave the domain even when both input words were representable.
fn binary(op: Op, a: u32, b: u32) -> Option<u32> {
    Some(match op {
        Op::Add => (a as i32).checked_add(b as i32)? as u32,
        Op::Subtract => (a as i32).checked_sub(b as i32)? as u32,
        Op::AddUnsigned => a.wrapping_add(b),
        Op::SubtractUnsigned => a.wrapping_sub(b),
        Op::And => a & b,
        Op::Or => a | b,
        Op::ExclusiveOr => a ^ b,
        Op::Nor => !(a | b),
        Op::SetLessThan => u32::from((a as i32) < (b as i32)),
        Op::SetLessThanUnsigned => u32::from(extend(a) < extend(b)),
        Op::DoublewordAdd | Op::DoublewordAddUnsigned => {
            project(extend(a).wrapping_add(extend(b)))?
        }
        Op::DoublewordSubtract | Op::DoublewordSubtractUnsigned => {
            project(extend(a).wrapping_sub(extend(b)))?
        }
    })
}

// Encoded shift amounts have already been checked. Variable shifts take
// five or six low bits of the count register, including the 32..63 forms.
fn shift(op: Shift, x: u32, amount: u32) -> Option<u32> {
    match op {
        Shift::LeftLogical => Some(x.wrapping_shl(amount)),
        Shift::RightLogical => Some(x.wrapping_shr(amount)),
        Shift::RightArithmetic => Some((x as i32).wrapping_shr(amount) as u32),
        Shift::DoublewordLeftLogical => project(extend(x).wrapping_shl(amount)),
        Shift::DoublewordRightLogical => project(extend(x).wrapping_shr(amount)),
        Shift::DoublewordRightArithmetic => {
            project(i64::from(x as i32).wrapping_shr(amount) as u64)
        }
    }
}

fn result(ins: &I, pc: u64, read: impl Fn(&L) -> Option<u32>) -> Option<u32> {
    let reg = |r| if r == R::ZERO { Some(0) } else { read(&G(r)) };
    match *ins {
        I::LoadUpperImmediate { immediate, .. } => Some(u32::from(immediate) << 16),
        I::LogicalImmediate {
            operation,
            source,
            immediate,
            ..
        } => {
            let n = u32::from(immediate);
            Some(match operation {
                Logic::And if n == 0 => 0,
                Logic::And => reg(source)? & n,
                Logic::Or => reg(source)? | n,
                Logic::ExclusiveOr => reg(source)? ^ n,
            })
        }
        I::ImmediateArithmetic {
            operation,
            source,
            immediate,
            ..
        } => {
            let op = match operation {
                Imm::Add => Op::Add,
                Imm::AddUnsigned => Op::AddUnsigned,
                Imm::SetLessThan => Op::SetLessThan,
                Imm::SetLessThanUnsigned => Op::SetLessThanUnsigned,
                Imm::DoublewordAdd => Op::DoublewordAdd,
                Imm::DoublewordAddUnsigned => Op::DoublewordAddUnsigned,
            };
            binary(op, reg(source)?, i32::from(immediate) as u32)
        }
        I::ThreeRegister {
            operation,
            left,
            right,
            ..
        } => binary(operation, reg(left)?, reg(right)?),
        I::ShiftImmediate {
            operation,
            source,
            amount,
            ..
        } => shift(operation, reg(source)?, u32::from(amount)),
        I::ShiftVariable {
            operation,
            source,
            amount_register,
            ..
        } => shift(operation, reg(source)?, reg(amount_register)?),
        I::Jump { link: true, .. }
        | I::JumpRegister { link: Some(_), .. }
        | I::SignBranch { link: true, .. } => project(pc.wrapping_add(8)),
        // Includes loads, SC/SCD results, HI/LO and coprocessor transfers.
        _ => None,
    }
}

macro_rules! implement {
    ($cpu:ty) => {
        impl RegisterProfile for $cpu {
            inline_encoding!();

            const RETAIN_INSTRUCTIONS: bool = true;

            fn tracks(location: &L) -> bool {
                matches!(location, G(_))
            }

            fn initial(location: &L) -> Option<u32> {
                (*location == G(R::ZERO)).then_some(0)
            }

            fn accepts_input(_: &AnalysisPoint, location: &L, _: u32) -> bool {
                matches!(location, G(r) if *r != R::ZERO)
            }

            fn slot(_: &I, _: &AnalysisPoint) -> bool {
                // No PC-relative data operands. The profile validates the
                // instruction pair. The graph also requires ordinary flow
                // and an unchanged FR profile at each executed slot.
                true
            }

            fn constant(
                ins: &I,
                at: &AnalysisPoint,
                _: &L,
                read: impl Fn(&L) -> Option<u32>,
            ) -> Option<u32> {
                // Each folded instruction has just one GPR destination.
                // The common dispatcher established an unconditional write.
                result(ins, at.location, read)
            }
        }
    };
}
implement!(Vr4300Fr0);
implement!(Vr4300Fr1);
