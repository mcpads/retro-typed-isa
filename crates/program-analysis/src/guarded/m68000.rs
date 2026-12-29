//! M68000PRM §§1 and 4. DBcc tests the CCR before the word decrement.
//! A taken branch and its new counter must come from the same input.
use super::{Guard, status::status};
use crate::profiles::m68000::{data, evaluate};
use ::m68000::{
    AnalysisPoint, BranchKind, Condition, ConditionCode as F, Instruction as I, Location as L,
    Mc68000,
};
use typed_isa_core::ProfileSemantics;

const BITS: [(L, u8); 4] = [
    (L::ConditionCode(F::Negative), 8),
    (L::ConditionCode(F::Zero), 4),
    (L::ConditionCode(F::Carry), 2),
    (L::ConditionCode(F::Overflow), 1),
];

fn passes(cc: Condition, flags: u8) -> bool {
    evaluate(cc, |f| {
        Mc68000::flag_value(flags, &L::ConditionCode(f)).map(|n| n != 0)
    })
    .expect("every Bcc predicate uses only N, Z, C and V")
}

impl Guard for Mc68000 {
    fn fits_value(l: &L, n: u32) -> bool {
        match l {
            L::DataRegister { byte_len: 1, .. } => n <= 0xff,
            L::DataRegister { byte_len: 2, .. } => n <= 0xffff,
            L::ConditionCode(_) => n <= 1,
            L::DataRegister { byte_len: 4, .. } | L::AddressRegister(_) => true,
            _ => false,
        }
    }

    fn flag_value(flags: u8, l: &L) -> Option<u32> {
        super::status::bit(&BITS, flags, l)
    }

    fn branch(ins: &I, flags: u8, read: impl Fn(&L) -> Option<u32>) -> Option<bool> {
        match *ins {
            I::Branch {
                kind: BranchKind::Conditional(cc),
                ..
            } => Some(passes(cc, flags)),
            I::DecrementBranch {
                condition,
                register,
                ..
            } => Some(!passes(condition, flags) && data(register, 2, read)? != 0),
            _ => None,
        }
    }

    fn next_flags(
        ins: &I,
        point: &AnalysisPoint,
        facts: &ProfileSemantics<Self>,
        flags: u8,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> u16 {
        status::<Self>(ins, point, facts, flags, read, &BITS)
    }

    fn written(
        ins: &I,
        point: &AnalysisPoint,
        facts: &ProfileSemantics<Self>,
        flags: u8,
        l: &L,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> Option<u32> {
        if let I::DecrementBranch {
            condition,
            register,
            ..
        } = *ins
            && let L::DataRegister {
                register: r,
                byte_len: n,
            } = *l
            && r == register
        {
            let old = data(r, n, read)?;
            return update_count(passes(condition, flags), old, n);
        }
        crate::written_constant::<Self>(ins, point, facts, l, read)
    }
}

fn update_count(pass: bool, old: u32, width: u8) -> Option<u32> {
    if pass {
        return Some(old);
    }
    Some(match width {
        1 => u32::from((old as u8).wrapping_sub(1)),
        2 | 4 => (old & 0xffff_0000) | u32::from((old as u16).wrapping_sub(1)),
        _ => return None,
    })
}

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(7)]
fn dbcc_counter() {
    use ::m68000::DataRegister::D0;
    let old: u32 = kani::any();
    let z: bool = kani::any();
    let ins = I::DecrementBranch {
        condition: Condition::Equal,
        register: D0,
        displacement: 2,
    };
    let long = L::DataRegister {
        register: D0,
        byte_len: 4,
    };
    let flags = u8::from(z) * 4;
    let taken = Mc68000::branch(&ins, flags, |l| (*l == long).then_some(old));
    let word = old % 65536;
    let expected = if z {
        old
    } else {
        old / 65536 * 65536 + (word + 65535) % 65536
    };
    assert_eq!(taken, Some(!z && expected % 65536 != 65535));
    assert_eq!(
        update_count(passes(Condition::Equal, flags), old, 4),
        Some(expected)
    );
    assert_eq!(
        update_count(passes(Condition::Equal, flags), word, 2),
        Some(expected % 65536)
    );
    assert_eq!(
        update_count(passes(Condition::Equal, flags), old % 256, 1),
        Some(expected % 256)
    );
}
