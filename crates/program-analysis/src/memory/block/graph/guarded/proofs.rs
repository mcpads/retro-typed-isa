//! Zilog UM008011-0816 pp. 132–143. Derive flags from the last
//! subtraction and the initial count, independently of the exit rule.
use super::{super::cpu::Model, Block, MAX_ALTERNATIVES};
use crate::memory::block::Z80Entry;
use z80::{
    Instruction::{Cpdr, Cpir, Lddr, Ldir},
    Z80,
};

#[kani::proof]
fn z80_repeat_exit_flags() {
    let flags = kani::any::<u8>() % 16;
    let down: bool = kani::any();
    let entry = Z80Entry {
        hl: kani::any(),
        de: Some(kani::any()),
        bc: kani::any(),
    };
    let limit = if entry.bc == 0 {
        65536
    } else {
        u32::from(entry.bc)
    };
    let copy = if down { Lddr } else { Ldir };
    let end = Block::z80(&copy, entry).unwrap().exit(limit).unwrap();
    assert_eq!(
        Z80::exit_flags(&copy, flags, Some(end)),
        1 << (flags / 2 * 2)
    );

    let op = if down { Cpdr } else { Cpir };
    let n = 1 + u32::from(kani::any::<u16>());
    kani::assume(n <= limit);
    let end = Block::z80(&op, entry).unwrap().exit(n).unwrap();
    let actual = Z80::exit_flags(&op, flags, Some(end));
    let a: u8 = kani::any();
    let outcome = |byte: u8, remaining: u32| -> u16 {
        let difference = (u16::from(a) + 256 - u16::from(byte)) % 256;
        let sign = u8::from(difference >= 128);
        let zero = u8::from(difference == 0);
        let carry = flags / 2 % 2;
        let pv = u8::from(remaining > 0);
        1 << (8 * sign + 4 * zero + 2 * carry + pv)
    };
    // Every concrete stop is admitted.
    let byte = kani::any();
    if n == limit || a == byte {
        assert_ne!(actual & outcome(byte, limit - n), 0);
    }
    // Conversely, exhibit a legal last byte for every admitted assignment.
    let last = outcome(a, 0) | outcome(a.wrapping_add(1), 0) | outcome(a.wrapping_sub(1), 0);
    let first = outcome(a, limit - 1);
    assert_eq!(actual, if n == limit { last } else { first });
    if limit > MAX_ALTERNATIVES as u32 {
        assert_eq!(Z80::exit_flags(&op, flags, None), first | last);
    }
}
