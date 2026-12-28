//! Toshiba CPU900H-57/58/119/123/127. Check symbolic call control and
//! the stack primitive. Decoded operation selection is checked by Lean.
use super::*;

#[kani::proof]
fn guarded_call() {
    let cc = kani::any::<u8>() & 15;
    let next =
        AnalysisPoint::with_current_bank(kani::any::<u32>() & 0xff_ffff, kani::any::<u8>() & 3);
    let address: u16 = kani::any();
    let flow = conditional_indirect_transfer(
        Condition::from_code(cc),
        OperandAddress::Direct16(address),
        next,
        true,
    );
    assert_eq!(flow.fallthrough, (cc != 8).then_some(next));
    match flow.action {
        ControlAction::Continue => assert_eq!(cc, 0),
        ControlAction::LinkedTransfer {
            target: ControlTarget::Direct(p),
            return_site,
        } => {
            assert!(cc != 0);
            assert_eq!(return_site, next);
            assert_eq!(p.location, u32::from(address));
            assert_eq!(p.current_bank, next.current_bank);
        }
        _ => panic!("unexpected call action"),
    }
}

#[kani::proof]
#[kani::unwind(4)]
fn stack_transfer() {
    let len = if kani::any() {
        1
    } else if kani::any() {
        2
    } else if kani::any() {
        4
    } else {
        6
    };
    let when = if kani::any() {
        AccessOccurrence::Always
    } else {
        AccessOccurrence::Conditional
    };
    let kind = if kani::any() {
        AccessKind::Read
    } else {
        AccessKind::Write
    };
    let mut facts = Vec::with_capacity(3);
    stack_access(&mut facts, len, kind, when);
    assert_eq!(facts.len(), 3);
    let mut found = 0;
    for a in &facts {
        assert_eq!(a.occurrence, when);
        match a.location {
            Location::Implicit(ImplicitState::StackPointer) => {
                found |= if a.kind == AccessKind::Write { 1 } else { 2 }
            }
            Location::Memory(m) => {
                assert_eq!(a.kind, kind);
                assert_eq!(m.byte_len, len);
                let start = if kind == AccessKind::Read {
                    0
                } else {
                    -i32::from(len)
                };
                assert_eq!(m.stack_offset(), Some(start));
                found |= 4;
            }
            _ => panic!("unexpected stack effect"),
        }
    }
    assert_eq!(found, 7);
}

// CPU900H-46. Compare the actual byte enumeration to half-open
// intervals. The relation is independent of the separate selector gate.
#[kani::proof]
#[kani::unwind(5)]
fn control_views() {
    let view = || {
        let code: u8 = kani::any();
        let (size, width) = match kani::any::<u8>() {
            0 => (OperandSize::Byte, 1),
            1 => (OperandSize::Word, 2),
            _ => (OperandSize::Long, 4),
        };
        let start = u16::from(code);
        (control_location(code, size), start, start + width)
    };
    let (a, x, y) = view();
    let (b, l, r) = view();
    let expected = if x == l && y == r {
        StorageRelation::Same
    } else if y <= l || r <= x {
        StorageRelation::Disjoint
    } else {
        StorageRelation::Overlapping
    };
    assert_eq!(storage_relation(&a, &b), expected);
}
