//! Intel 80386 Programmer's Reference Manual §§3.2, 3.5 and Appendices C/D.
//! CS.D selects defaults. A 67h override selects the other counter even
//! when the near-transfer operand and SS.B have different widths.
use super::{
    Guard,
    alu::{C, P, ResultBits, S, V, Z, arithmetic, logical},
    status::{matching, status},
};
use crate::profiles::i386::{pointer, register, replace, source, view};
use ::i386::{
    AnalysisPoint, BinaryOperation as B, Condition, Flag, GeneralRegister as G, I386Code16,
    I386Code32, Instruction, Location as L, LoopCondition as Loop, Operand as O, Operation as Op,
    Register8, Register32, UnaryOperation as U,
};
use typed_isa_core::ProfileSemantics;

const BITS: [(L, u8); 5] = [
    (L::Flag(Flag::Parity), P),
    (L::Flag(Flag::Sign), S),
    (L::Flag(Flag::Zero), Z),
    (L::Flag(Flag::Carry), C),
    (L::Flag(Flag::Overflow), V),
];

fn selected(cc: Condition, flags: u8) -> bool {
    use Condition::*;
    let below = flags & C != 0;
    let equal = flags & Z != 0;
    let sign = flags & S != 0;
    let overflow = flags & V != 0;
    let even = flags & P != 0;
    match cc {
        Overflow => overflow,
        NotOverflow => !overflow,
        Below => below,
        NotBelow => !below,
        Equal => equal,
        NotEqual => !equal,
        BelowOrEqual => below || equal,
        Above => !below && !equal,
        Sign => sign,
        NotSign => !sign,
        Parity => even,
        NotParity => !even,
        Less => sign != overflow,
        GreaterOrEqual => sign == overflow,
        LessOrEqual => equal || sign != overflow,
        Greater => !equal && sign == overflow,
    }
}

fn branch(ins: &Instruction, flags: u8, read: impl Fn(&L) -> Option<u32>) -> Option<bool> {
    let counter = || {
        let size = ins.prefixes().effective_address_size(ins.code_mode());
        register(pointer(size, Register32::Ecx), read)
    };
    Some(match ins.operation() {
        Op::ConditionalJump(cc) => selected(cc, flags),
        Op::JumpCounterZero => counter()? == 0,
        Op::Loop(condition) => {
            let gate = match condition {
                Loop::Always => true,
                Loop::Equal => flags & Z != 0,
                Loop::NotEqual => flags & Z == 0,
            };
            // The reduced decrement is zero exactly for an incoming one.
            gate && counter()? != 1
        }
        _ => return None,
    })
}

fn compute(
    ins: &Instruction,
    flags: u8,
    read: impl Fn(&L) -> Option<u32> + Copy,
) -> Option<ResultBits> {
    let (O::GeneralRegister(dst), rest) = ins.operands().split_first()? else {
        return None;
    };
    let mask = view(*dst).2;
    let old = || register(*dst, read);
    let carry = flags & C != 0;
    let mut result = match (ins.operation(), rest) {
        (Op::Binary(op), [src]) => {
            let same = src == &O::GeneralRegister(*dst);
            if same
                && matches!(
                    op,
                    B::Compare | B::Subtract | B::SubtractWithBorrow | B::ExclusiveOr
                )
            {
                return Some(arithmetic(
                    mask,
                    0,
                    0,
                    true,
                    op == B::SubtractWithBorrow && carry,
                ));
            }
            let y = source(src, read)? & mask;
            let x = old();
            match op {
                B::Add | B::AddWithCarry => {
                    arithmetic(mask, x?, y, false, op == B::AddWithCarry && carry)
                }
                B::Subtract | B::Compare | B::SubtractWithBorrow => {
                    arithmetic(mask, x?, y, true, op == B::SubtractWithBorrow && carry)
                }
                B::Test | B::And if y == 0 => logical(mask, 0),
                B::Or if y == mask => logical(mask, mask),
                B::Test | B::And => logical(mask, x? & y),
                B::Or => logical(mask, x? | y),
                B::ExclusiveOr => logical(mask, x? ^ y),
            }
        }
        (Op::Unary(U::Increment), []) => arithmetic(mask, old()?, 1, false, false),
        (Op::Unary(U::Decrement), []) => arithmetic(mask, old()?, 1, true, false),
        (Op::Unary(U::Negate), []) => arithmetic(mask, 0, old()?, true, false),
        _ => return None,
    };
    if matches!(ins.operation(), Op::Unary(U::Increment | U::Decrement)) {
        result.flags = (result.flags & !C) | (flags & C);
    }
    Some(result)
}

fn update(ins: &Instruction, flags: u8, read: impl Fn(&L) -> Option<u32> + Copy) -> Option<u32> {
    let exact = |f: u8| 1u32 << f;
    Some(match ins.operation() {
        Op::ClearCarry => exact(flags & !C),
        Op::SetCarry => exact(flags | C),
        Op::ComplementCarry => exact(flags ^ C),
        Op::StoreAhIntoFlags => {
            let ah = register(G::Byte(Register8::Ah), read)?;
            let mut next = flags & V;
            for (bit, index) in [(0x80, S), (0x40, Z), (4, P), (1, C)] {
                if ah & bit != 0 {
                    next |= index;
                }
            }
            exact(next)
        }
        Op::Binary(_) | Op::Unary(_) => {
            if let Some(result) = compute(ins, flags, read) {
                return Some(exact(result.flags));
            }
            // Logic always clears CF and OF, even on an unknown load.
            if matches!(
                ins.operation(),
                Op::Binary(B::And | B::Or | B::ExclusiveOr | B::Test)
            ) {
                matching(u32::MAX, C | V, 0)
            } else {
                return None;
            }
        }
        _ => return None,
    })
}

macro_rules! profile {
    ($cpu:ty) => {
        impl Guard for $cpu {
            const ENTRY: u32 = u32::MAX;

            fn fits_value(l: &L, n: u32) -> bool {
                match *l {
                    L::GeneralRegister(r) => n <= view(r).2,
                    L::Flag(_) => n <= 1,
                    L::SegmentRegister(_) => n <= u16::MAX.into(),
                    _ => true,
                }
            }

            fn flag_value(flags: u8, l: &L) -> Option<u32> {
                super::status::bit(&BITS, flags, l)
            }

            fn scratch_location(l: &L) -> bool {
                matches!(l, L::GeneralRegister(_)) || Self::flag_value(0, l).is_some()
            }

            fn branch(
                ins: &Instruction,
                flags: u8,
                read: impl Fn(&L) -> Option<u32>,
            ) -> Option<bool> {
                branch(ins, flags, read)
            }

            fn next_flags(
                ins: &Instruction,
                at: &AnalysisPoint,
                facts: &ProfileSemantics<Self>,
                flags: u8,
                read: impl Fn(&L) -> Option<u32> + Copy,
            ) -> u32 {
                update(ins, flags, read)
                    .unwrap_or_else(|| status::<Self>(ins, at, facts, flags, read, &BITS))
            }

            fn written(
                ins: &Instruction,
                at: &AnalysisPoint,
                facts: &ProfileSemantics<Self>,
                flags: u8,
                l: &L,
                read: impl Fn(&L) -> Option<u32> + Copy,
            ) -> Option<u32> {
                // SETcc and arithmetic can replace a subregister, including
                // a high byte. Retain only independently known other bits.
                if let (L::GeneralRegister(target), Some(O::GeneralRegister(dst))) =
                    (*l, ins.operands().first())
                {
                    let value = match ins.operation() {
                        Op::SetCondition(cc) => Some(u32::from(selected(cc, flags))),
                        Op::Binary(_) | Op::Unary(_) => compute(ins, flags, read).map(|r| r.value),
                        _ => None,
                    };
                    if let Some(value) = value {
                        return replace(target, *dst, value, read);
                    }
                }
                crate::written_constant::<Self>(ins, at, facts, l, read)
            }
        }
    };
}

profile!(I386Code16);
profile!(I386Code32);

#[cfg(kani)]
mod proofs;
