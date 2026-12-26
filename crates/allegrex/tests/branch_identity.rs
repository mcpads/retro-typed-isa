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

#[test]
fn only_the_taken_edge_observes_a_prefix_written_in_a_likely_slot() {
    use allegrex::{SourcePrefixState, decode_word};
    use typed_isa_core::{FlowError, FlowGraph};

    // BEQL at,zero,dest / VPFXS. Give the graph the two possible
    // destinations as external edges so both contexts can be inspected.
    let at = P::new(0x1000, VfpuPrefixState::inactive());
    let ins = |pc, word| (pc, decode_word(word, pc).unwrap());
    let seq = [ins(0x1000, 0x5020_0002), ins(0x1004, 0xdc0a_cad8)];
    let g = FlowGraph::<Allegrex>::propagate_with_slots(&seq, at, |_, _| true).unwrap();
    assert_eq!(
        g.external_successors(0).unwrap(),
        [P::new(0x1008, at.prefixes)]
    );
    assert_eq!(g.slot_owner(1), Some(0));
    let [taken] = g.external_successors(1).unwrap() else {
        panic!()
    };
    assert_eq!(taken.location, 0x100c);
    assert!(matches!(taken.prefixes.source, SourcePrefixState::Known(_)));

    // Both paths now reach 0x100c. The two contexts must not coalesce.
    let joined = [
        seq[0].clone(),
        seq[1].clone(),
        ins(0x1008, 0),
        ins(0x100c, 0),
    ];
    assert!(matches!(
        FlowGraph::<Allegrex>::propagate_with_slots(&joined, at, |_, _| true),
        Err(FlowError::ConflictingEntry(3))
    ));
}
