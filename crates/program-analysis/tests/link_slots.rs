//! IDT R30xx table 2.6b and MIPS32 Vol. II BLTZAL/BGEZAL. The
//! non-calling path executes the slot and continues at PC + 8.
//! BLTZALL/BGEZALL instead annul that slot on the non-calling path.
use allegrex::{Allegrex, AnalysisPoint, SourcePrefixState, VfpuPrefixState};
use program_analysis::{RegisterAnalysis, RegisterProfile};
use psx_r3000a::{Location::Gpr, PsxR3000A as Psx, Register as R};
use typed_isa_core::{
    FlowGraph,
    PathAction::{Continue, Exit, ResumeCall},
    PathError, PathPolicy,
};

// REGIMM, rs=a0, rt=16/17, displacement 3. The callee is at 16.
const LINKS: [u32; 2] = [0x0490_0003, 0x0491_0003];

#[test]
fn mandatory_slot_has_a_non_calling_successor_and_an_opaque_exit() {
    for owner in LINKS {
        // ADDIU t0,ra,1 observes the link in the slot. Put the callee in
        // the inventory to catch accidentally traversing a named target.
        let code = [(16, 0), (8, 0), (4, 0x27e8_0001), (0, owner)]
            .map(|(pc, word)| (pc, psx_r3000a::decode_word(word, pc).unwrap()));
        let t = Gpr(R::T0);
        let facts = RegisterAnalysis::<Psx>::analyze(&code, 0, &[Gpr(R::RA), t]).unwrap();
        let graph = facts.graph();
        assert_eq!(graph.successors(0).unwrap(), [1]);
        assert_eq!(graph.slot_owner(1), Some(0));
        assert_eq!(graph.successors(1).unwrap(), [2], "{owner:08x}");
        assert_eq!(graph.predecessors(2).unwrap(), [1]);
        assert_eq!(graph.input_index(2), Some(1));
        assert_eq!(graph.input_index(3), None);
        assert!(graph.opaque_exits().eq([1]));
        assert_eq!(facts.before(2, &t).unwrap().constant, Some(9));
        // An otherwise unused register is still live on the calling arm.
        assert_eq!(graph.live_in(&Gpr(R::T1), |_| false), [true, true, false]);
    }
}

#[test]
fn only_an_executed_slot_carries_its_prefix_to_the_external_fallthrough() {
    let at = AnalysisPoint::new(0, VfpuPrefixState::inactive());
    for owner in LINKS {
        for likely in [false, true] {
            let branch = if likely { owner | 0x0002_0000 } else { owner };
            let code = [(0, branch), (4, 0xdc0a_cad8)] // VPFXS
                .map(|(pc, word)| (pc, allegrex::decode_word(word, pc).unwrap()));
            let graph =
                FlowGraph::<Allegrex>::propagate_with_slots(&code, at, |_, _| true).unwrap();
            let owner = graph.external_successors(0).unwrap();
            let slot = graph.external_successors(1).unwrap();
            if likely {
                assert_eq!(owner, [AnalysisPoint::new(8, at.prefixes)]);
                assert!(slot.is_empty());
            } else {
                assert!(owner.is_empty());
                assert_eq!(slot.len(), 1, "{branch:08x}");
                assert_eq!(slot[0].location, 8);
                assert!(matches!(
                    slot[0].prefixes.source,
                    SourcePrefixState::Known(_)
                ));
            }
            assert!(graph.opaque_exits().eq([1]));
        }
    }
}

#[test]
fn a_fixed_sign_has_only_one_arm_and_only_a_definite_call_can_resume() {
    // BLTZAL zero,16 is never taken. BGEZAL zero,16 is always taken.
    for (branch, calls) in [(0x0410_0003, false), (0x0411_0003, true)] {
        let code = [(0, branch), (4, 0), (8, 0x0200_0008), (12, 0)] // JR s0 / NOP
            .map(|(pc, word)| (pc, psx_r3000a::decode_word(word, pc).unwrap()));
        let graph = FlowGraph::<Psx>::propagate_with_slots(&code, 0, Psx::slot).unwrap();
        assert_eq!(graph.input_index(2), (!calls).then_some(2));
        assert!(graph.external_successors(1).unwrap().is_empty());
        assert!(graph.opaque_exits().eq([if calls { 1 } else { 3 }]));

        FlowGraph::<Psx>::verify_paths(&code, 0, Psx::slot, (), |step, _| {
            Ok::<_, ()>(match step.index {
                1 if calls => ResumeCall,
                3 => Exit,
                _ => Continue,
            })
        })
        .unwrap();
    }
}

#[test]
fn a_shared_address_does_not_summarize_the_calling_arm() {
    // BGEZAL a0,8 / NOP / JR s0 / NOP. Fallthrough, callee and link
    // all name 8. Only the non-calling path is a local successor.
    let code = [(0, 0x0491_0001), (4, 0), (8, 0x0200_0008), (12, 0)]
        .map(|(pc, word)| (pc, psx_r3000a::decode_word(word, pc).unwrap()));
    let graph = FlowGraph::<Psx>::propagate_with_slots(&code, 0, Psx::slot).unwrap();
    assert_eq!(graph.successors(1).unwrap(), [2]);
    assert!(graph.opaque_exits().eq([1, 3]));
    for action in [Continue, ResumeCall, Exit] {
        let result = FlowGraph::<Psx>::verify_paths_with_policy(
            &code,
            0,
            Psx::slot,
            (),
            |_, _| Some(()),
            PathPolicy::default(),
            |step, _| {
                Ok::<_, ()>(match step.index {
                    1 => action,
                    3 => Exit,
                    _ => Continue,
                })
            },
        );
        assert!(
            matches!(result, Err(PathError::Unsupported(1))),
            "{result:?}"
        );
    }
}

#[test]
fn additional_reads_use_discovery_order_and_stop_at_earlier_writes() {
    // BLTZAL a0,32 / NOP / ADDU t1,t0,zero / ORI t0,zero,1 /
    // NOP / ORI t0,zero,2 / NOP. The inventory is reversed.
    let code = [
        (24, 0),
        (20, 0x3408_0002),
        (16, 0),
        (12, 0x3408_0001),
        (8, 0x0100_4821),
        (4, 0),
        (0, 0x0490_0007),
    ]
    .map(|(pc, word)| (pc, psx_r3000a::decode_word(word, pc).unwrap()));
    let graph = FlowGraph::<Psx>::propagate_with_slots(&code, 0, Psx::slot).unwrap();
    let t = Gpr(R::T0);
    let external = |pc: &u32| *pc == 28;
    let base = graph.live_in(&t, external);
    assert_eq!(base, [true, true, true, false, false, false, true]);
    assert_eq!(graph.live_in_with_reads(&t, external, |_| false), base);
    // Demand the old t0 at the second ORI. The first ORI kills it.
    assert_eq!(graph.input_index(5), Some(1));
    assert_eq!(
        graph.live_in_with_reads(&t, external, |node| node == 5),
        [true, true, true, false, true, true, true]
    );
}
