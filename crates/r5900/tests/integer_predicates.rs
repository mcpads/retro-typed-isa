//! EE Core ISA v6, trap operations, non-saturating ADD/SUB and MOVN/MOVZ.
use r5900::{
    AnalysisPoint, Boundary, GeneralRegister as R, Location as L, R5900 as C,
    SystemControlRegister as Cp,
};
use typed_isa_core::{
    AccessKind as K, AccessOccurrence as O, ControlAction as A, ControlBoundary as B,
    StaticSemantics,
};
fn facts(word: u32) -> r5900::InstructionSemantics {
    C::decode_with_semantics(&word.to_le_bytes(), &AnalysisPoint::new(0x1000))
        .unwrap()
        .1
}
#[test]
fn integer_predicates_select_the_trap_and_the_cause_write_together() {
    for (word, taken) in [
        (0x00840034, Some(true)),  // teq a0,a0
        (0x00840036, Some(false)), // tne a0,a0
        (0x00800031, Some(true)),  // tgeu a0,zero
        (0x00800033, Some(false)), // tltu a0,zero
        (0x00850032, None),        // tlt a0,a1
        (0x0408ffff, Some(true)),  // tgei zero,-1
        (0x0409ffff, Some(false)), // tgeiu zero,-1
        (0x040bffff, Some(true)),  // tltiu zero,-1
        (0x048b0000, Some(false)), // tltiu a0,0
        (0x048c0000, None),        // teqi a0,0
    ] {
        let f = facts(word);
        let flow = f.control_flow;
        if taken == Some(false) {
            assert_eq!(flow.action, A::Continue);
        } else {
            assert!(matches!(
                flow.action,
                A::Boundary(B::Trap {
                    kind: Boundary::IntegerTrap,
                    ..
                })
            ));
        }
        assert_eq!(
            flow.fallthrough,
            (taken != Some(true)).then_some(AnalysisPoint::new(0x1004)),
            "{word:08x}"
        );
        let cause = f
            .location_accesses
            .iter()
            .find(|x| x.location == L::SystemControl(Cp::Cause) && x.kind == K::Write)
            .map(|x| x.occurrence);
        assert_eq!(
            cause,
            match taken {
                Some(true) => Some(O::Always),
                Some(false) => None,
                None => Some(O::Conditional),
            }
        );
    }
}
fn access(w: u32, r: R, k: K) -> Option<O> {
    facts(w)
        .location_accesses
        .into_iter()
        .find(|x| matches!(x.location,L::General(g) if g.register==r) && x.kind == k)
        .map(|x| x.occurrence)
}
#[test]
fn zero_determines_movz_and_movn_but_an_unknown_predicate_is_read_unconditionally() {
    for (w, expected) in [
        (0x0080080a, Some(O::Always)),
        (0x0080080b, None),
        (0x0085080a, Some(O::Conditional)),
        (0x0085080b, Some(O::Conditional)),
    ] {
        assert_eq!(access(w, R::AT, K::Write), expected);
        assert_eq!(access(w, R::A0, K::Read), expected);
    }
    assert_eq!(access(0x0085080a, R::A1, K::Read), Some(O::Always));
    assert_eq!(access(0x0084080b, R::A0, K::Read), Some(O::Always));
}
#[test]
fn adding_zero_and_subtracting_self_do_not_trap() {
    for word in [
        0x00800820, 0x0080082c, 0x00840822, 0x0084082e, 0x20810000, 0x60018000,
    ] {
        let f = facts(word);
        assert_eq!(f.control_flow.action, A::Continue, "{word:08x}");
        assert!(
            !f.location_accesses
                .iter()
                .any(|a| matches!(a.location, L::SystemControl(_)))
        );
        assert_eq!(access(word, R::AT, K::Write), Some(O::Always));
    }
    // 0 - MIN can still overflow.
    assert_eq!(access(0x0004082e, R::AT, K::Write), Some(O::Conditional));
}
