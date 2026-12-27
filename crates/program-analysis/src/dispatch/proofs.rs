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
