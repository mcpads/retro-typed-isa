// Guard.two_states in Proofs/Guard.lean. Observe BEQ at an in-range
// selector with zero peers and at the first excluded ID with peers set
// to one. Register zero ignores writes.
#[cfg(feature = "psx-r3000a")]
#[kani::proof]
fn unsigned_guard() {
    use psx_r3000a::Register as R;

    let reg = || R::new(kani::any::<u8>() & 31).unwrap();
    let (s, f, a, b) = (reg(), reg(), reg(), reg());
    let limit: i16 = kani::any();
    let n = limit as u32;
    let branches = |x: u32, peer: u32| {
        let read = |r: R| {
            if r.index() == 0 {
                0
            } else if r == f {
                u32::from(x < n)
            } else if r == s {
                x
            } else {
                peer
            }
        };
        read(a) == read(b)
    };
    let valid = (1..=32767).contains(&n) && s.index() > 0 && f.index() > 0 && s != f;
    let expected = valid && !branches(0, 0) && branches(n, 1);
    assert_eq!(super::unsigned_guard(s, f, limit, a, b), expected);
}

#[cfg(feature = "psx-r3000a")]
#[kani::proof]
fn all_selectors() {
    use super::Dispatch;
    let a: u32 = kani::any();
    let b: u32 = kani::any();
    let c: u32 = kani::any();
    let fallback: u32 = kani::any();
    let selector: u32 = kani::any();
    let d = Dispatch {
        jump: 0x100,
        selector: psx_r3000a::Register::A0,
        cases: vec![a, b, c],
        fallback,
    };
    let target = match selector {
        0 => a,
        1 => b,
        2 => c,
        _ => fallback,
    };
    assert_eq!(d.destination(selector), target);
}

#[cfg(feature = "z80")]
#[kani::proof]
fn compare_flags() {
    use crate::RegisterProfile;
    use z80::{AluOperation, ByteRegister, Flag, Instruction, Location, Z80};
    let x: u8 = kani::any();
    let k: u8 = kani::any();
    let op = Instruction::AluImm(AluOperation::Cp, k);
    let test = |flag| {
        Z80::constant(&op, &0, &Location::Flag(flag), |l| {
            (*l == Location::ByteRegister(ByteRegister::A)).then_some(u32::from(x))
        })
    };
    assert_eq!(test(Flag::Zero), Some(u32::from(x == k)));
    assert_eq!(test(Flag::Carry), Some(u32::from(x < k)));
}
