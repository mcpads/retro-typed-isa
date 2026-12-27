//! Symbolic counterparts of the single-entry and ordered reference contracts.
use super::*;
use typed_isa_core::{
    AccessOccurrence, DelaySlotExecution as Slot, Destination, DirectControlKind as Direct,
    ReferenceKind,
};

#[kani::proof]
fn incoming_edge() {
    let entry: (u32, u8) = kani::any();
    let target: (u32, u8) = kani::any();
    let offset: usize = kani::any();
    let delayed: bool = kani::any();
    let loses_profile: bool = kani::any();
    let (kind, ordinary) = match kani::any::<u8>() {
        0 => (EdgeKind::Fallthrough, !loses_profile),
        1 => (EdgeKind::Direct(Direct::Transfer), true),
        2 => (EdgeKind::Direct(Direct::LinkedTransfer), true),
        3 => (EdgeKind::DelaySlot(Slot::Always), false),
        4 => (EdgeKind::DelaySlot(Slot::WhenTransferOccurs), false),
        5 => (EdgeKind::DelaySlot(Slot::WhenFallthroughOccurs), false),
        6 => (EdgeKind::ReturnSite, true),
        7 => (EdgeKind::BoundaryTarget, true),
        _ => (EdgeKind::Resume, true),
    };
    let edge = SequenceEdge {
        source: 0,
        kind,
        target,
        destination: Destination::External,
    };
    let got = permits_edge(&entry, offset, &edge, delayed, || loses_profile);
    if offset > 0 || delayed || target.0 != entry.0 || target.1 != entry.1 {
        assert!(!got);
    } else {
        assert_eq!(got, ordinary);
    }
}

type Ref = StaticReference<(u16, u8)>;

fn reference() -> Ref {
    Ref {
        target: kani::any(),
        kind: match kani::any::<u8>() {
            0 => ReferenceKind::Address,
            1 => ReferenceKind::Read,
            _ => ReferenceKind::Write,
        },
        occurrence: if kani::any() {
            AccessOccurrence::Always
        } else {
            AccessOccurrence::Conditional
        },
    }
}

#[kani::proof]
#[kani::unwind(5)]
fn reference_sequence() {
    let a = [reference(), reference(), reference()];
    let b = [reference(), reference(), reference()];
    let n = kani::any::<usize>() & 3;
    let m = kani::any::<usize>() & 3;
    let positions: [usize; 3] = kani::any();
    let got = unchanged_references(
        a[..n].iter().enumerate(),
        positions.into_iter().zip(b[..m].iter()),
    );
    let same = |i: usize| {
        a[i].target.0 == b[i].target.0
            && a[i].target.1 == b[i].target.1
            && a[i].kind == b[i].kind
            && a[i].occurrence == b[i].occurrence
    };
    let expected = n == m && (n == 0 || same(0)) && (n < 2 || same(1)) && (n < 3 || same(2));
    assert_eq!(got, expected);
}
