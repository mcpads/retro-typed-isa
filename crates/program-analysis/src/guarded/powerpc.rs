//! IBM Gekko §§2.3.4.4, 12 (BC, BCCTR, BCLR and integer comparisons).
//! CR0 is a path key. Every other BI can be tracked as an individual
//! register. Read the old CTR and the selected CR bit independently.
use super::{Guard, status::status};
use powerpc_gekko_750cl::{
    AnalysisPoint, ConditionRegisterBit as Bit, GeneralRegister, Instruction, InstructionForm as F,
    Location as L, Operand as O, PowerPc750Cl, PowerPcGekko, SpecialPurposeRegister as Spr,
};
use std::cmp::Ordering;
use typed_isa_core::ProfileSemantics;

const CTR: L = L::SpecialPurposeRegister(Spr::Count);
const XER: L = L::SpecialPurposeRegister(Spr::Xer);

fn cr(n: u8) -> L {
    L::ConditionBit(Bit::new(n).expect("CR bit within its field"))
}

fn outcome(options: u8, counter: Option<u32>, bit: Option<bool>) -> Option<bool> {
    // BO[4] is the prediction hint, with IBM numbering from the left.
    let count = if options & 4 != 0 {
        Some(true)
    } else {
        counter.map(|v| (v.wrapping_sub(1) == 0) == (options & 2 != 0))
    };
    let condition = if options & 16 != 0 {
        Some(true)
    } else {
        bit.map(|value| value == (options & 8 != 0))
    };
    match (count, condition) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

fn logical(form: F, a: bool, b: bool) -> bool {
    match form {
        F::Crand => a && b,
        F::Crandc => a && !b,
        F::Creqv => a == b,
        F::Crnand => !(a && b),
        F::Crnor => !(a || b),
        F::Cror => a || b,
        F::Crorc => a || !b,
        F::Crxor => a != b,
        _ => unreachable!("three CR bit operands"),
    }
}

// Unknown bits are independent unless both source fields name the same
// bit. A self-XOR clears it even if the old value was unavailable.
fn boolean(form: F, a: Bit, b: Bit, read: impl Fn(&L) -> Option<u32>) -> Option<bool> {
    let left = read(&L::ConditionBit(a));
    let right = read(&L::ConditionBit(b));
    let mut value = None;
    for x in [false, true] {
        for y in [false, true] {
            if (a == b && x != y)
                || left.is_some_and(|n| n != u32::from(x))
                || right.is_some_and(|n| n != u32::from(y))
            {
                continue;
            }
            let current = logical(form, x, y);
            if value.replace(current).is_some_and(|n| n != current) {
                return None;
            }
        }
    }
    value
}

fn compare(
    form: F,
    a: GeneralRegister,
    b: O,
    read: impl Fn(&L) -> Option<u32>,
) -> Option<Ordering> {
    if b == O::GeneralRegister(a) {
        return Some(Ordering::Equal);
    }
    let left = read(&L::GeneralRegister(a))?;
    let right = match b {
        O::SignedImmediate(n) => i32::from(n) as u32,
        O::UnsignedImmediate(n) => u32::from(n),
        O::GeneralRegister(r) => read(&L::GeneralRegister(r))?,
        _ => return None,
    };
    Some(if matches!(form, F::Cmp | F::Cmpi) {
        (left as i32).cmp(&(right as i32))
    } else {
        left.cmp(&right)
    })
}

// Known record results compare as signed words against zero. Only the
// listed non-OE forms can use the old XER.SO unconditionally.
fn record(i: &Instruction, read: impl Fn(&L) -> Option<u32>) -> Option<u32> {
    use O::{GeneralRegister as R, SignedImmediate as I, UnsignedImmediate as U};
    let reg = |r| read(&L::GeneralRegister(r));
    Some(match (i.form(), i.operands()) {
        (F::Andi_, &[R(_), R(a), U(n)]) => reg(a)? & u32::from(n),
        (F::Andis_, &[R(_), R(a), U(n)]) => reg(a)? & (u32::from(n) << 16),
        (F::Addic_, &[R(_), R(a), I(n)]) => reg(a)?.wrapping_add_signed(n.into()),
        (F::Add, &[R(_), R(a), R(b)]) => reg(a)?.wrapping_add(reg(b)?),
        (F::Subf, &[R(_), R(a), R(b)]) => reg(b)?.wrapping_sub(reg(a)?),
        (F::And, &[R(_), R(a), R(b)]) => reg(a)? & reg(b)?,
        (F::Or, &[R(_), R(a), R(b)]) => reg(a)? | reg(b)?,
        (F::Xor, &[R(_), R(a), R(b)]) => {
            if a == b {
                0
            } else {
                reg(a)? ^ reg(b)?
            }
        }
        _ => return None,
    })
}

fn written_bit(i: &Instruction, bit: Bit, read: impl Fn(&L) -> Option<u32> + Copy) -> Option<bool> {
    use O::{ConditionRegisterBit as B, ConditionRegisterField as C, GeneralRegister as R};
    let index = bit.value();
    let pos = index % 4;
    let so = || Some(read(&XER)? >> 31 != 0);
    let order = match (i.form(), i.operands()) {
        (F::Cmp | F::Cmpl | F::Cmpi | F::Cmpli, &[C(_), R(a), b]) => {
            if pos == 3 {
                return so();
            }
            compare(i.form(), a, b, read)?
        }
        (F::Mcrf, &[C(_), C(src)]) => return Some(read(&cr(4 * src.value() + pos))? != 0),
        (F::Mcrxr, _) => return Some(read(&XER)? & (1 << (31 - pos)) != 0),
        (F::Mtcrf, &[_, R(src)]) => {
            return Some(read(&L::GeneralRegister(src))? & (1 << (31 - index)) != 0);
        }
        (form, &[B(_), B(a), B(b)]) => return boolean(form, a, b, read),
        _ => {
            let value = record(i, read)?;
            if pos == 3 {
                return if i.modifiers().overflow { None } else { so() };
            }
            (value as i32).cmp(&0)
        }
    };
    Some(
        pos == match order {
            Ordering::Less => 0,
            Ordering::Greater => 1,
            Ordering::Equal => 2,
        },
    )
}

macro_rules! guard {
    ($cpu:ty) => {
        impl Guard for $cpu {
            fn flag_value(flags: u8, location: &L) -> Option<u32> {
                if let L::ConditionBit(bit) = *location
                    && bit.value() < 4
                {
                    return Some(u32::from((flags >> (3 - bit.value())) & 1));
                }
                None
            }

            fn fits_value(l: &L, n: u32) -> bool {
                crate::profiles::powerpc::fits(l, n)
            }

            fn scratch_location(l: &L) -> bool {
                matches!(l, L::GeneralRegister(_) | L::ConditionBit(_))
            }

            fn register_branch(i: &Instruction) -> bool {
                matches!(i.form(), F::Bc | F::Bclr | F::Bcctr)
            }

            fn branch(i: &Instruction, _: u8, read: impl Fn(&L) -> Option<u32>) -> Option<bool> {
                let [O::BranchOptions(opts), O::ConditionRegisterBit(bit), ..] = i.operands()
                else {
                    return None;
                };
                let bo = opts.value();
                let count = if bo & 4 == 0 { read(&CTR) } else { None };
                let condition = if bo & 16 == 0 {
                    read(&L::ConditionBit(*bit)).map(|n| n != 0)
                } else {
                    None
                };
                outcome(bo, count, condition)
            }

            fn next_flags(
                i: &Instruction,
                point: &AnalysisPoint,
                facts: &ProfileSemantics<Self>,
                flags: u8,
                read: impl Fn(&L) -> Option<u32> + Copy,
            ) -> u32 {
                let bits = [(cr(0), 8), (cr(1), 4), (cr(2), 2), (cr(3), 1)];
                let produced = status::<Self>(i, point, facts, flags, read, &bits);
                // Even an unknown integer comparison sets exactly one
                // of LT/GT/EQ. Arbitrary CR writes have no such rule.
                let domain = match (i.form(), i.operands()) {
                    (F::Cmp | F::Cmpl | F::Cmpi | F::Cmpli, [O::ConditionRegisterField(d), ..])
                        if d.value() == 0 =>
                    {
                        (3 << 2) | (3 << 4) | (3 << 8)
                    }
                    _ => Self::ENTRY,
                };
                produced & domain
            }

            fn written(
                i: &Instruction,
                point: &AnalysisPoint,
                facts: &ProfileSemantics<Self>,
                _: u8,
                location: &L,
                read: impl Fn(&L) -> Option<u32> + Copy,
            ) -> Option<u32> {
                if let L::ConditionBit(bit) = *location {
                    return written_bit(i, bit, read).map(u32::from);
                }
                crate::written_constant::<Self>(i, point, facts, location, read)
            }
        }
    };
}
guard!(PowerPcGekko);
guard!(PowerPc750Cl);

#[cfg(kani)]
mod proofs;
