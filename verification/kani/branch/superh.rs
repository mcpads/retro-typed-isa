//! Common SH-2/SH-4 typed targets. Widen before reducing modulo 2^32.
//! The companion byte tests cover the codecs and the FPSCR and bank context.
use sh2::Instruction as A;
use sh4::Instruction as B;

#[kani::proof]
fn branches() {
    let pc = kani::any::<u32>() & !1;
    let d = kani::any::<i8>();
    let dest = Some((i64::from(pc) + 4 + i64::from(d) * 2) as u32);
    assert_eq!(A::Bt { disp: d }.branch_target(pc), dest);
    assert_eq!(A::Bf { disp: d }.branch_target(pc), dest);
    assert_eq!(A::Bts { disp: d }.branch_target(pc), dest);
    assert_eq!(A::Bfs { disp: d }.branch_target(pc), dest);
    assert_eq!(B::Bt { disp: d }.branch_target(pc), dest);
    assert_eq!(B::Bf { disp: d }.branch_target(pc), dest);
    assert_eq!(B::Bts { disp: d }.branch_target(pc), dest);
    assert_eq!(B::Bfs { disp: d }.branch_target(pc), dest);

    let raw = kani::any::<u16>() & 0x0fff;
    let disp = super::signed(u32::from(raw), 12) as i16;
    let dest = Some((i64::from(pc) + 4 + i64::from(disp) * 2) as u32);
    assert_eq!(A::Bra { disp }.branch_target(pc), dest);
    assert_eq!(A::Bsr { disp }.branch_target(pc), dest);
    assert_eq!(B::Bra { disp }.branch_target(pc), dest);
    assert_eq!(B::Bsr { disp }.branch_target(pc), dest);
}

#[kani::proof]
fn literals() {
    let pc = kani::any::<u32>() & !1;
    let disp = kani::any::<u8>();
    let base = u64::from(pc) + 4;
    let half = Some((base + 2 * u64::from(disp)) as u32);
    let word = Some(((base / 4 + u64::from(disp)) * 4) as u32);
    let rn = sh2::Register::R3;
    assert_eq!(A::MovWPcRel { disp, rn }.literal_pool_address(pc), half);
    assert_eq!(A::MovLPcRel { disp, rn }.literal_pool_address(pc), word);
    assert_eq!(A::Mova { disp }.literal_pool_address(pc), word);
    let rn = sh4::Register::R3;
    assert_eq!(B::MovWPcRel { disp, rn }.literal_pool_address(pc), half);
    assert_eq!(B::MovLPcRel { disp, rn }.literal_pool_address(pc), word);
    assert_eq!(B::Mova { disp }.literal_pool_address(pc), word);
}
