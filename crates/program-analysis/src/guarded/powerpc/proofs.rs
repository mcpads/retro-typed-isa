//! IBM BO table and CR truth tables. These witnesses distinguish every
//! completion of missing count and condition inputs.
use super::*;

#[kani::proof]
fn counter_and_condition() {
    let bo = kani::any::<u8>() % 32;
    let ctr: Option<u32> = kani::any();
    let bit: Option<bool> = kani::any();
    let branch = |count: u32, flag: bool| {
        let relation = match bo / 8 {
            0 => !flag,
            1 => flag,
            _ => true,
        };
        let passes = match bo / 2 % 4 {
            0 => count != 1, // Decrement produces nonzero.
            1 => count == 1,
            _ => true,
        };
        relation && passes
    };
    let c0 = ctr.unwrap_or(0);
    let c1 = ctr.unwrap_or(1);
    let f0 = bit.unwrap_or(false);
    let f1 = bit.unwrap_or(true);
    let pick = branch(c0, f0);
    let unanimous = branch(c0, f1) == pick && branch(c1, f0) == pick && branch(c1, f1) == pick;
    assert_eq!(outcome(bo, ctr, bit), unanimous.then_some(pick));
}

#[kani::proof]
#[kani::unwind(4)]
fn logical_truth_tables() {
    let (op, mask) = match kani::any::<u8>() % 8 {
        0 => (F::Crand, 0b1000u8),
        1 => (F::Crandc, 0b0100),
        2 => (F::Creqv, 0b1001),
        3 => (F::Crnand, 0b0111),
        4 => (F::Crnor, 0b0001),
        5 => (F::Cror, 0b1110),
        6 => (F::Crorc, 0b1101),
        _ => (F::Crxor, 0b0110),
    };
    let same: bool = kani::any();
    let a: Option<bool> = kani::any();
    let b: Option<bool> = kani::any();
    let left = Bit::new(0).unwrap();
    let right = Bit::new(if same { 0 } else { 31 }).unwrap();
    let possible = match a {
        Some(false) => 0b0011,
        Some(true) => 0b1100,
        None => 0b1111,
    } & if same {
        0b1001
    } else {
        match b {
            Some(false) => 0b0101,
            Some(true) => 0b1010,
            None => 0b1111,
        }
    };
    let observed = boolean(op, left, right, |l| {
        if l == &L::ConditionBit(left) {
            a.map(u32::from)
        } else {
            b.map(u32::from)
        }
    });
    assert_eq!(
        observed,
        if mask & possible == 0 {
            Some(false)
        } else if !mask & possible == 0 {
            Some(true)
        } else {
            None
        }
    );
}

#[kani::proof]
fn signed_and_unsigned_immediate() {
    let word: u32 = kani::any();
    let d: u16 = kani::any();
    let r = GeneralRegister::new(3).unwrap();
    let read = |_: &L| Some(word);
    let expected = if d >= 32768 {
        i64::from(d) - 65536
    } else {
        i64::from(d)
    };
    let signed = if word >= 0x80000000 {
        i64::from(word) - (1i64 << 32)
    } else {
        i64::from(word)
    };
    assert_eq!(
        compare(F::Cmpi, r, O::SignedImmediate(d as i16), read),
        Some(signed.cmp(&expected))
    );
    assert_eq!(
        compare(F::Cmpli, r, O::UnsignedImmediate(d), read),
        Some(i64::from(word).cmp(&i64::from(d)))
    );
}
