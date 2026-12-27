//! V-series short Jcc after establishing the unprefixed two-byte extent.
//! Compare IP relative to the end of the instruction. IP wraps in its segment.
use super::*;

#[kani::proof]
#[kani::unwind(7)]
fn short_jcc() {
    use Condition::*;
    let cc = kani::any::<usize>() & 15;
    let cond = [O, No, B, Nb, E, Ne, Be, A, S, Ns, P, Np, L, Ge, Le, G][cc];
    let seg = kani::any();
    let pc: u16 = kani::any();
    let d: i8 = kani::any();
    let at = AnalysisPoint::new(
        CodeLocation { seg, off: pc },
        InterruptState::EnableAfterNextInstruction,
    );
    let op = Instruction::Jcc { cond, target: d };
    let next = successor(&op, at, advance(at.location, 2));
    let flow = control_flow(&op, at, next);
    let point =
        |n: i32| AnalysisPoint::new(CodeLocation { seg, off: n as u16 }, InterruptState::Enabled);
    let end = i32::from(pc) + 2;
    assert_eq!(
        flow.action,
        ControlAction::Transfer {
            target: ControlTarget::Direct(point(end + i32::from(d)))
        }
    );
    assert_eq!(flow.fallthrough, Some(point(end)));
    assert!(flow.delay_slot.is_none());
}

// Conditions and their complements have identical input sets. Keep
// the flag slices concrete so each check has a known loop bound.
#[kani::proof]
#[kani::unwind(5)]
fn jcc_inputs() {
    use Condition::*;
    use Flag::{Carry, Overflow, Parity, Sign, Zero};
    let bit = |flag| match flag {
        Overflow => 1,
        Carry => 2,
        Zero => 4,
        Sign => 8,
        Parity => 16,
        _ => panic!("unexpected Jcc flag"),
    };
    let check = |cc, expected| {
        let mut accesses = Vec::with_capacity(3);
        read_condition(&mut accesses, cc, AccessOccurrence::Always);
        let mut flags = 0;
        for a in &accesses {
            assert_eq!(a.kind, AccessKind::Read);
            assert_eq!(a.occurrence, AccessOccurrence::Always);
            let Location::Flag(f) = a.location else {
                panic!("expected flag read")
            };
            flags |= bit(f);
        }
        assert_eq!(flags, expected);
    };
    let pair = |a, b, mask| {
        check(a, mask);
        check(b, mask);
    };
    pair(O, No, bit(Overflow));
    pair(B, Nb, bit(Carry));
    pair(E, Ne, bit(Zero));
    pair(Be, A, bit(Carry) | bit(Zero));
    pair(S, Ns, bit(Sign));
    pair(P, Np, bit(Parity));
    pair(L, Ge, bit(Sign) | bit(Overflow));
    pair(Le, G, bit(Sign) | bit(Overflow) | bit(Zero));
}
