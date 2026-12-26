//! Allegrex BEQL/BNEL and BLTZALL, MIPS32 Vol. II. Only an executed
//! slot can consume the pending VFPU prefix.
use allegrex::{
    Allegrex, AnalysisPoint as P, GeneralRegister as R, Location as L, VfpuPrefixState,
};
use typed_isa_core::{AccessKind, ControlAction as A, DelaySlotExecution, StaticSemantics};

#[test]
fn the_likely_fallthrough_bypasses_the_slot_and_retains_prefix_state() {
    let at = |p| P::new(p, VfpuPrefixState::inactive());
    let facts = |word: u32| {
        Allegrex::decode_with_semantics(&word.to_le_bytes(), &at(0x1000))
            .unwrap()
            .1
    };
    let equal = facts(0x5000_0001);
    assert_eq!(equal.control_flow.fallthrough, None);
    assert_eq!(
        equal.control_flow.delay_slot.unwrap().execution,
        DelaySlotExecution::Always
    );
    for word in [0x5421_0002, 0x0412_0002] {
        let f = facts(word);
        assert_eq!(f.control_flow.action, A::Continue);
        assert_eq!(f.control_flow.fallthrough, Some(at(0x1008)));
        assert_eq!(f.control_flow.delay_slot, None);
        assert_eq!(
            f.location_accesses
                .iter()
                .any(|a| a.location == L::GeneralRegister(R::RA) && a.kind == AccessKind::Write),
            word == 0x0412_0002
        );
    }
    let unknown = facts(0x5020_0002);
    assert_eq!(unknown.control_flow.fallthrough, Some(at(0x1008)));
    assert_eq!(
        unknown.control_flow.delay_slot.unwrap().execution,
        DelaySlotExecution::WhenTransferOccurs
    );
}
