//! Zilog UM008011-0816, jump, call and return groups.
//! S,Z,C,P/V are the four bits used by documented condition selectors.
use super::{Guard, status::status};
use crate::profiles::z80::evaluate;
use ::z80::{ByteRegister, Condition, Flag as F, Instruction as I, Location as L, Z80};
use typed_isa_core::ProfileSemantics;

const BITS: [(L, u8); 4] = [
    (L::Flag(F::Sign), 8),
    (L::Flag(F::Zero), 4),
    (L::Flag(F::Carry), 2),
    (L::Flag(F::ParityOverflow), 1),
];

fn passes(cc: Condition, flags: u8) -> bool {
    evaluate(cc, |f| Z80::flag_value(flags, &L::Flag(f)))
        .expect("every Z80 condition uses S, Z, C or P/V")
}

impl Guard for Z80 {
    fn fits_value(l: &L, n: u32) -> bool {
        match l {
            L::Flag(_) => n <= 1,
            L::ByteRegister(_) => n <= 0xff,
            L::StackPointer => n <= 0xffff,
            _ => false,
        }
    }

    fn flag_value(flags: u8, l: &L) -> Option<u32> {
        super::status::bit(&BITS, flags, l)
    }

    fn executes(ins: &I, flags: u8) -> bool {
        match *ins {
            I::CallCond(cc, _) | I::RetCond(cc) => passes(cc, flags),
            _ => true,
        }
    }

    fn branch(ins: &I, flags: u8, read: impl Fn(&L) -> Option<u32>) -> Option<bool> {
        match *ins {
            I::JpCond(cc, _) | I::JrCond(cc, _) => Some(passes(cc, flags)),
            I::Djnz(_) => Some(read(&L::ByteRegister(ByteRegister::B))? != 1),
            _ => None,
        }
    }

    fn next_flags(
        ins: &I,
        point: &u16,
        facts: &ProfileSemantics<Self>,
        flags: u8,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> u32 {
        status::<Self>(ins, point, facts, flags, read, &BITS)
    }

    fn written(
        ins: &I,
        point: &u16,
        facts: &ProfileSemantics<Self>,
        _: u8,
        l: &L,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> Option<u32> {
        match (ins, l) {
            (I::CallCond(..), L::StackPointer) => Some((read(l)? as u16).wrapping_sub(2).into()),
            (I::RetCond(_), L::StackPointer) => Some((read(l)? as u16).wrapping_add(2).into()),
            _ => crate::written_constant::<Self>(ins, point, facts, l, read),
        }
    }
}

#[cfg(kani)]
#[kani::proof]
fn djnz_counter() {
    use crate::RegisterProfile;
    let old = u32::from(kani::any::<u8>());
    let after = (old + 255) % 256;
    let b = L::ByteRegister(ByteRegister::B);
    let read = |l: &L| (*l == b).then_some(old);
    let ins = I::Djnz(0);
    assert_eq!(Z80::branch(&ins, kani::any(), read), Some(after != 0));
    assert_eq!(Z80::constant(&ins, &0, &b, read), Some(after));
}
