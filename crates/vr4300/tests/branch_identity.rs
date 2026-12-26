//! NEC U10504E, BEQL, BNEL and BLTZALL. FR does not affect these predicates.
use typed_isa_core::{AccessKind, ControlAction as A, DelaySlotExecution, StaticSemantics};
use vr4300::{AnalysisPoint as P, GeneralRegister as R, Location as L, Vr4300Fr0, Vr4300Fr1};

#[test]
fn an_annulled_slot_cannot_change_the_fr_profile_or_introduce_a_call() {
    for word in [0x5021_0003u32, 0x5421_0003, 0x0412_0003] {
        let p = P::new(0x8000_0000);
        let (_, f) = Vr4300Fr0::decode_with_semantics(&word.to_be_bytes(), &p).unwrap();
        assert_eq!(
            f,
            Vr4300Fr1::decode_with_semantics(&word.to_be_bytes(), &p)
                .unwrap()
                .1
        );
        if word == 0x5021_0003 {
            assert_eq!(f.control_flow.fallthrough, None);
            assert_eq!(
                f.control_flow.delay_slot.unwrap().execution,
                DelaySlotExecution::Always
            );
        } else {
            assert_eq!(f.control_flow.action, A::Continue);
            assert_eq!(f.control_flow.fallthrough, Some(P::new(0x8000_0008)));
            assert_eq!(f.control_flow.delay_slot, None);
        }
        assert_eq!(
            f.location_accesses
                .iter()
                .any(|a| a.location == L::GeneralRegister(R::RA) && a.kind == AccessKind::Write),
            word == 0x0412_0003
        );
    }
}
