//! Zilog Z80 CPU User Manual UM008011-0816. See Table 1, EI, LD A,I,
//! LD A,R and the description of the Memory Refresh (R) Register.
use typed_isa_core::{AccessKind, AccessOccurrence, FlowGraph, StaticSemantics, TypedIsa};
use z80::{Instruction, Location, Z80};

fn op(bytes: &[u8]) -> Instruction {
    *Z80::decode_one(bytes, &0).unwrap().instruction()
}

fn always(ins: &Instruction, location: Location, kind: AccessKind) -> bool {
    Z80::semantics(ins, &0)
        .unwrap()
        .location_accesses
        .iter()
        .any(|a| {
            a.location == location && a.kind == kind && a.occurrence == AccessOccurrence::Always
        })
}

#[test]
fn ei_sets_both_flip_flops_and_still_delays_interrupt_acceptance() {
    let ei = op(&[0xfb]);
    for bit in [
        Location::Iff1,
        Location::Iff2,
        Location::PendingInterruptEnable,
    ] {
        assert!(always(&ei, bit, AccessKind::Write), "{bit:?}");
    }
}

#[test]
fn ld_a_i_or_r_after_ei_uses_the_new_iff2() {
    // No intervening asynchronous interrupt. The P/V result is independent
    // of IFF2 on entry to EI, while a NOP preserves that dependency.
    for last in [0x57, 0x5f] {
        let after_di = [(0, op(&[0xf3])), (1, op(&[0xfb])), (2, op(&[0xed, last]))];
        let graph = FlowGraph::<Z80>::propagate(&after_di, 0).unwrap();
        assert_eq!(
            graph.live_in(&Location::Iff2, |_| false),
            [false, false, true]
        );
        for (first, incoming) in [(0x00, true), (0xf3, false), (0xfb, false)] {
            let code = [(0, op(&[first])), (1, op(&[0xed, last]))];
            let graph = FlowGraph::<Z80>::propagate(&code, 0).unwrap();
            assert_eq!(
                graph.live_in(&Location::Iff2, |_| false),
                [incoming, true],
                "bytes {first:02x} ed {last:02x}"
            );
        }
    }
}

#[test]
fn fetch_updates_the_visible_refresh_counter() {
    // The exact number of increments depends on M1 cycles. This only
    // checks a dependency on the old R and a write to the next R.
    for bytes in [
        &[0x00][..],
        &[0x06, 0],
        &[0x76], // HALT entry, without counting repeated wait cycles
        &[0xcb, 0xc0],
        &[0xed, 0x5f],
        &[0xdd, 0x21, 0, 0],
        &[0xdd, 0xcb, 0, 0x46],
        &[0xfd, 0xcb, 0x80, 0x46],
    ] {
        let facts = Z80::semantics(&op(bytes), &0).unwrap();
        let mut counts = [0, 0];
        for a in facts.location_accesses {
            if a.location == Location::Refresh {
                assert_eq!(a.occurrence, AccessOccurrence::Always);
                counts[usize::from(a.kind == AccessKind::Write)] += 1;
            }
        }
        assert_eq!(counts, [1, 1], "{bytes:02x?}");
    }
}

#[test]
fn ld_a_r_samples_the_advanced_value_and_ld_r_a_replaces_it() {
    let sample = op(&[0xed, 0x5f]);
    assert!(always(&sample, Location::Refresh, AccessKind::Read));
    assert!(always(&sample, Location::Refresh, AccessKind::Write));
    let set = op(&[0xed, 0x4f]);
    assert!(always(&set, Location::Refresh, AccessKind::Write));
    assert!(
        !Z80::semantics(&set, &0)
            .unwrap()
            .may_read::<Z80>(&Location::Refresh)
    );
    let code = [(0, set), (2, op(&[0])), (3, sample)];
    let graph = FlowGraph::<Z80>::propagate(&code, 0).unwrap();
    assert_eq!(
        graph.live_in(&Location::Refresh, |_| false),
        [false, true, true]
    );
}
