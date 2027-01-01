use super::{Block, Exit, cpu::Model, for_each_exit, merge};

#[kani::proof]
#[kani::unwind(4)]
fn widened_assignment() {
    let a: [Option<u32>; 2] = kani::any();
    let b: [Option<u32>; 2] = kani::any();
    let mut out = a;
    merge(&mut out, &b);
    for i in 0..2 {
        assert!(out[i].is_none() || out[i] == a[i] && out[i] == b[i]);
        if let (Some(x), Some(y)) = (a[i], b[i]) {
            assert_eq!(out[i].is_some(), x == y);
        }
    }
}

#[cfg(feature = "z80-core")]
#[kani::proof]
#[kani::unwind(6)]
fn search_continuations() {
    use crate::memory::block::Z80Entry;
    use z80::{
        ByteRegister::*,
        Instruction::{Cpdr, Cpir},
        Location::ByteRegister as Reg,
        Z80,
    };
    let hl: u16 = kani::any();
    let count: u16 = kani::any();
    let down: bool = kani::any();
    let long = count == 0 || count > 256;
    kani::assume(count <= 3 || long);
    let op = if down { Cpdr } else { Cpir };
    let b = Block::z80(
        &op,
        Z80Entry {
            hl,
            de: None,
            bc: count,
        },
    )
    .unwrap();
    let mut n = 0u32;
    for_each_exit(Some(b), |exit| {
        n += 1;
        if long {
            assert!(exit.is_none());
        } else {
            let byte = |r| Z80::project(exit.unwrap(), &Reg(r)).unwrap();
            let next =
                (65536i32 + i32::from(hl) + if down { -(n as i32) } else { n as i32 }) % 65536;
            assert_eq!(byte(H) * 256 + byte(L), next as u32);
            assert_eq!(byte(B) * 256 + byte(C) + n, u32::from(count));
        }
    });
    assert_eq!(n, if long { 1 } else { u32::from(count) });
}

#[cfg(feature = "w65c816")]
#[kani::proof]
fn wide_exit_views() {
    use w65c816::{
        AccumulatorView::{Full, High, Low},
        Location::Register,
        RegisterLocation::*,
        W65C816M8X8 as W,
        Width::{Eight, Sixteen},
    };
    let c: u16 = kani::any();
    let x: u16 = kani::any();
    let y: u16 = kani::any();
    let dbr: u8 = kani::any();
    let project = |r| W::project(Exit::W65c816 { c, x, y, dbr }, &Register(r)).unwrap();
    assert_eq!(project(Accumulator(Full)), u32::from(c));
    assert_eq!(
        project(Accumulator(Low)) + 256 * project(Accumulator(High)),
        u32::from(c)
    );
    assert_eq!(project(X(Sixteen)), u32::from(x));
    assert_eq!(project(X(Eight)) + 256 * project(XHigh), u32::from(x));
    assert_eq!(project(Y(Sixteen)), u32::from(y));
    assert_eq!(project(Y(Eight)) + 256 * project(YHigh), u32::from(y));
    assert_eq!(project(DataBank), u32::from(dbr));
}
