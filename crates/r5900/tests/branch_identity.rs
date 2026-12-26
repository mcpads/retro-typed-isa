//! EE Core Instruction Set Manual, BEQL, BNEL and BLTZALL
//! (the operation on p. 42 explicitly nullifies the slot on false).
use r5900::{AnalysisPoint as P, GeneralRegister as R, Location as L, R5900};
use typed_isa_core::{AccessKind, ControlAction as A, DelaySlotExecution, StaticSemantics};

#[test]
fn a_known_likely_outcome_selects_the_slot_and_keeps_the_link_write() {
    let facts = |word: u32| {
        R5900::decode_with_semantics(&word.to_le_bytes(), &P::new(0x1000))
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
        assert_eq!(f.control_flow.fallthrough, Some(P::new(0x1008)));
        assert_eq!(f.control_flow.delay_slot, None);
        assert_eq!(
            f.location_accesses.iter().any(
                |a| matches!(a.location,L::General(g) if g.register==R::RA&&g.byte_len==8)
                    && a.kind == AccessKind::Write
            ),
            word == 0x0412_0002
        );
    }
}

#[test]
fn ee_branch_likely_can_skip_a_store_even_when_both_arms_target_pc_plus_eight() {
    use typed_isa_core::FlowGraph;
    // EE Core Instruction Set Manual p. 31, BEQL. Offset 1 makes the
    // taken destination equal the address after the annulled slot.
    let code = [(0x1000, 0x5020_0001), (0x1004, 0xac22_0000), (0x1008, 0)]
        .map(|(pc, word)| (pc, r5900::decode_word(word, pc).unwrap()));
    let g = FlowGraph::<R5900>::propagate_with_slots(&code, P::new(0x1000), |_, _| true).unwrap();
    assert_eq!(g.slot_owner(1), Some(0));
    assert_eq!(g.input_index(2), Some(2));
    assert_eq!(g.predecessors(2).unwrap(), [0, 1]);
    assert_eq!(g.successors(1).unwrap(), [2]);
}
