//! NEC U10504E ch. 16, TEQ..TNEI.
use typed_isa_core::{
    AccessKind as K, AccessOccurrence as O, ControlAction as A, ControlBoundary as B,
    StaticSemantics,
};
use vr4300::{AnalysisPoint, Boundary, Cp0Register as Cp, Location as L, Vr4300Fr1 as C};
fn facts(word: u32) -> vr4300::InstructionSemantics {
    C::decode_with_semantics(&word.to_be_bytes(), &AnalysisPoint::new(0x1000))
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
            .find(|x| x.location == L::Cp0(Cp::Cause) && x.kind == K::Write)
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
