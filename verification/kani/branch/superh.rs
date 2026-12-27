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

// The SH-4 counterpart checks the functions after FPSCR validation
// in crates/sh4/src/semantics/proofs.rs.
#[kani::proof]
#[kani::unwind(5)]
fn sh2_condition() {
    use sh2::{Location, SrField};
    use typed_isa_core::{
        ControlAction, ControlTarget, DelaySlot, DelaySlotExecution, StaticSemantics,
    };
    let pc = kani::any::<u32>() & !1;
    let disp: i8 = kani::any();
    let check = |op, delayed: bool| {
        let facts = sh2::Sh2::semantics(&op, &pc).unwrap();
        let mask = crate::inputs::reads(&facts.location_accesses, |loc| match loc {
            Location::SrField(SrField::T) => 1,
            _ => panic!("unexpected T branch input"),
        });
        assert_eq!(mask, 1);
        let target = (i64::from(pc) + 4 + 2 * i64::from(disp)) as u32;
        let next = (u64::from(pc) + if delayed { 4 } else { 2 }) as u32;
        let flow = facts.control_flow;
        assert_eq!(
            flow.action,
            ControlAction::Transfer {
                target: ControlTarget::Direct(target)
            }
        );
        assert_eq!(flow.fallthrough, Some(next));
        assert_eq!(
            flow.delay_slot,
            delayed.then_some(DelaySlot {
                point: (u64::from(pc) + 2) as u32,
                execution: DelaySlotExecution::Always,
            })
        );
    };
    check(A::Bt { disp }, false);
    check(A::Bf { disp }, false);
    check(A::Bts { disp }, true);
    check(A::Bfs { disp }, true);
}
