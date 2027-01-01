//! NEC V Series U11301E, BCWZ, DBNZ family and Appendix A.1.
//! The MZ profile admits its own instruction forms before this step.
//! Repeated memory operations retain the scalar API's refusal.
use super::{
    Guard,
    alu::{C, P, ResultBits, S, V, Z, arithmetic, logical},
    status::{bit, matching, status},
};
use crate::{
    memory::strings::StringProfile,
    profiles::v30::{bare, byte, replace, word},
};
use ::v30::{
    AnalysisPoint, Condition as Cond, Flag, Instruction as I, Location as L, LoopCondition as Loop,
    Operand as O, Register8 as B, Register16 as W, V30,
};
use typed_isa_core::ProfileSemantics;

const BITS: [(L, u8); 5] = [
    (L::Flag(Flag::Parity), P),
    (L::Flag(Flag::Sign), S),
    (L::Flag(Flag::Zero), Z),
    (L::Flag(Flag::Carry), C),
    (L::Flag(Flag::Overflow), V),
];

fn series<T: StringProfile>(ins: &T::Instruction) -> &I {
    bare(T::as_series(ins))
}

fn decision(op: &I, flags: u8, read: impl Fn(&L) -> Option<u32>) -> Option<bool> {
    let carry = flags & C != 0;
    let zero = flags & Z != 0;
    let sign = flags & S != 0;
    let overflow = flags & V != 0;
    let parity = flags & P != 0;
    let cx = || word(W::CX, &read);
    Some(match op {
        I::Jcc { cond, .. } => match cond {
            Cond::O => overflow,
            Cond::No => !overflow,
            Cond::B => carry,
            Cond::Nb => !carry,
            Cond::E => zero,
            Cond::Ne => !zero,
            Cond::Be => carry || zero,
            Cond::A => !carry && !zero,
            Cond::S => sign,
            Cond::Ns => !sign,
            Cond::P => parity,
            Cond::Np => !parity,
            Cond::L => sign != overflow,
            Cond::Ge => sign == overflow,
            Cond::Le => zero || sign != overflow,
            Cond::G => !zero && sign == overflow,
            Cond::Cxz => cx()? == 0,
        },
        I::Loop { condition, .. } => {
            let gate = match condition {
                Loop::Always => true,
                Loop::Equal => zero,
                Loop::NotEqual => !zero,
            };
            gate && cx()?.wrapping_sub(1) != 0
        }
        _ => return None,
    })
}

fn input(src: &O, read: impl Fn(&L) -> Option<u32>) -> Option<u32> {
    Some(match *src {
        O::Reg8(r) => byte(r, read)?.into(),
        O::Reg16(r) => word(r, read)?.into(),
        O::Imm8(n) => n.into(),
        O::Imm16(n) => n.into(),
        _ => return None,
    })
}

fn evaluate(op: &I, flags: u8, read: impl Fn(&L) -> Option<u32> + Copy) -> Option<(L, ResultBits)> {
    use I::*;
    let (dest, source) = match op {
        Add { dest, src }
        | Adc { dest, src }
        | Sub { dest, src }
        | Sbb { dest, src }
        | And { dest, src }
        | Or { dest, src }
        | Xor { dest, src }
        | Cmp { a: dest, b: src }
        | Test { a: dest, b: src } => (dest, Some(src)),
        Inc { dest } | Dec { dest } | Neg { dest } => (dest, None),
        _ => return None,
    };
    let (target, mask) = match *dest {
        O::Reg8(r) => (L::Register8(r), 0xff),
        O::Reg16(r) => (L::Register16(r), 0xffff),
        _ => return None,
    };
    let carry = flags & C != 0;
    let same = source == Some(dest);
    let x = || input(dest, read);
    let y = || input(source?, read);
    let mut result = match op {
        Cmp { .. } | Sub { .. } | Sbb { .. } | Xor { .. } if same => {
            arithmetic(mask, 0, 0, true, carry && matches!(op, Sbb { .. }))
        }
        Add { .. } | Adc { .. } => {
            arithmetic(mask, x()?, y()?, false, carry && matches!(op, Adc { .. }))
        }
        Sub { .. } | Sbb { .. } | Cmp { .. } => {
            arithmetic(mask, x()?, y()?, true, carry && matches!(op, Sbb { .. }))
        }
        Inc { .. } | Dec { .. } => arithmetic(mask, x()?, 1, matches!(op, Dec { .. }), false),
        Neg { .. } => arithmetic(mask, 0, x()?, true, false),
        Test { .. } | And { .. } if y() == Some(0) => logical(mask, 0),
        Test { .. } | And { .. } => logical(mask, x()? & y()?),
        Or { .. } if y() == Some(mask) => logical(mask, mask),
        Or { .. } => logical(mask, x()? | y()?),
        Xor { .. } => logical(mask, x()? ^ y()?),
        _ => return None,
    };
    if matches!(op, Inc { .. } | Dec { .. }) {
        result.flags = (result.flags & !C) | (flags & C);
    }
    Some((target, result))
}

fn update(op: &I, flags: u8, read: impl Fn(&L) -> Option<u32> + Copy) -> Option<u32> {
    if let Some((_, r)) = evaluate(op, flags, read) {
        return Some(1 << r.flags);
    }
    let next = match op {
        I::Clc => flags & !C,
        I::Stc => flags | C,
        I::Cmc => flags ^ C,
        I::Sahf => {
            let ah = byte(B::AH, read)?;
            super::alu::from_ah(flags, ah)
        }
        I::And { .. } | I::Or { .. } | I::Xor { .. } | I::Test { .. } => {
            return Some(matching(u32::MAX, C | V, 0));
        }
        _ => return None,
    };
    Some(1 << next)
}

macro_rules! profile {
    ($cpu:ty) => {
        impl Guard for $cpu {
            const ENTRY: u32 = u32::MAX;

            fn fits_value(l: &L, n: u32) -> bool {
                match l {
                    L::Register8(_) => n <= 0xff,
                    L::Flag(_) | L::ModeWriteEnable => n <= 1,
                    L::Register16(_) | L::Flags | L::SegmentRegister(_) => n <= 0xffff,
                    _ => true,
                }
            }

            fn flag_value(flags: u8, l: &L) -> Option<u32> {
                bit(&BITS, flags, l)
            }

            fn scratch_location(l: &L) -> bool {
                matches!(l, L::Register8(_) | L::Register16(_)) || Self::flag_value(0, l).is_some()
            }

            fn branch(
                ins: &Self::Instruction,
                flags: u8,
                read: impl Fn(&L) -> Option<u32>,
            ) -> Option<bool> {
                decision(series::<Self>(ins), flags, read)
            }

            fn next_flags(
                ins: &Self::Instruction,
                at: &AnalysisPoint,
                facts: &ProfileSemantics<Self>,
                flags: u8,
                read: impl Fn(&L) -> Option<u32> + Copy,
            ) -> u32 {
                update(series::<Self>(ins), flags, read)
                    .unwrap_or_else(|| status::<Self>(ins, at, facts, flags, read, &BITS))
            }

            fn written(
                ins: &Self::Instruction,
                at: &AnalysisPoint,
                facts: &ProfileSemantics<Self>,
                flags: u8,
                l: &L,
                read: impl Fn(&L) -> Option<u32> + Copy,
            ) -> Option<u32> {
                let op = series::<Self>(ins);
                if matches!(l, L::Register8(_) | L::Register16(_)) {
                    if matches!(op, I::Loop { .. }) {
                        let next = word(W::CX, read)?.wrapping_sub(1);
                        return replace(l, &L::Register16(W::CX), next.into(), read);
                    }
                    if let Some((dest, result)) = evaluate(op, flags, read) {
                        return replace(l, &dest, result.value, read);
                    }
                }
                crate::written_constant::<Self>(ins, at, facts, l, read)
            }
        }
    };
}

profile!(V30);
#[cfg(feature = "v30mz")]
profile!(v30mz::V30Mz);

#[cfg(kani)]
mod proofs;
