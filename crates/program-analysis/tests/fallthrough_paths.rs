use program_analysis::RegisterProfile;
use sh2::{Instruction as H, Sh2};
use typed_isa_core::{FlowGraph, PathAction::*, PathError};

#[test]
fn only_an_ordinary_instruction_can_leave_at_the_named_point() {
    let region = |code: &[(u32, H)], next| {
        FlowGraph::<Sh2>::verify_fallthrough_paths(
            code,
            0,
            Sh2::slot,
            (),
            |_, _| None,
            next,
            |step, _| {
                Ok::<_, ()>(if step.successors.is_empty() {
                    Exit
                } else {
                    Continue
                })
            },
        )
    };
    region(&[(0, H::Nop)], 2).unwrap();
    assert!(matches!(
        region(&[(0, H::Nop)], 4),
        Err(PathError::Outside(0))
    ));
    assert!(region(&[(0, H::Nop), (2, H::Nop)], 2).is_err());
    assert!(region(&[(0, H::Nop), (6, H::Nop)], 2).is_err());
    for op in [H::Bra { disp: 0 }, H::Bsr { disp: 8 }, H::Rts, H::Rte] {
        // The slot by itself would fall through to 4.
        assert!(region(&[(0, op), (2, H::Nop)], 4).is_err(), "{op:?}");
    }
    assert!(region(&[(0, H::Sleep)], 2).is_err());
    assert!(region(&[(0, H::Bt { disp: 0 }), (2, H::Nop)], 4).is_err());
    // Even a conditional branch with identical destinations is a transfer.
    assert!(region(&[(0, H::Bf { disp: -1 })], 2).is_err());
    assert!(region(&[(0, H::Bra { disp: -2 }), (2, H::Nop)], 4).is_err());
    let closed =
        FlowGraph::<Sh2>::verify_paths(&[(0, H::Nop)], 0, Sh2::slot, (), |_, _| Ok::<_, ()>(Exit));
    assert!(matches!(closed, Err(PathError::Outside(0))));
}

#[test]
fn a_call_must_resume_after_its_slot_inside_the_region() {
    let code = [(4, H::Nop), (0, H::Bsr { disp: 8 }), (2, H::Nop)];
    let check = |slot, last| {
        FlowGraph::<Sh2>::verify_fallthrough_paths(
            &code,
            0,
            Sh2::slot,
            false,
            |_, _| None,
            6,
            |step, seen| match (step.index, step.slot_owner, step.successors) {
                (1, None, [2]) if !*seen => Ok(Continue),
                (2, Some(1), [0]) => {
                    *seen = true;
                    Ok(slot)
                }
                (0, None, []) if *seen => Ok(last),
                _ => Err("bad edge"),
            },
        )
    };
    check(ResumeCall, Exit).unwrap();
    assert!(matches!(
        check(Continue, Exit),
        Err(PathError::Action(2, ResumeCall))
    ));
    assert!(matches!(
        check(ResumeCall, Continue),
        Err(PathError::Action(0, Exit))
    ));
}

#[test]
fn exit_context_must_match_and_other_returns_remain_closed() {
    use sh4::{
        AnalysisPoint as ShPoint, FloatBank, GeneralRegisterBank, Instruction as I, Register,
        Sh4Pr0Sz0,
    };
    let at = |pc| {
        ShPoint::for_profile::<Sh4Pr0Sz0>(pc, GeneralRegisterBank::Primary, FloatBank::Primary)
    };
    assert!(
        FlowGraph::<Sh4Pr0Sz0>::verify_fallthrough_paths(
            &[(0, I::LdcSr { rm: Register::R3 })],
            at(0),
            Sh4Pr0Sz0::slot,
            (),
            |_, _| None,
            at(2),
            |_, _| Ok::<_, ()>(Exit)
        )
        .is_err()
    );

    use arm7tdmi::{AnalysisPoint, Arm7TdmiArm, ProcessorMode::System, decode_arm_bytes};
    let mov = decode_arm_bytes(&0xe1a0_0000u32.to_le_bytes()).unwrap();
    let check = |next| {
        FlowGraph::<Arm7TdmiArm>::verify_fallthrough_paths(
            &[(0, mov)],
            AnalysisPoint::arm(0, System),
            |_, _| false,
            (),
            |_, _| None,
            next,
            |_, _| Ok::<_, ()>(Exit),
        )
    };
    check(AnalysisPoint::arm(4, System)).unwrap();
    assert!(check(AnalysisPoint::thumb(4, System)).is_err());

    use sm83::{Instruction as G, Sm83};
    for op in [G::ReturnFromInterrupt, G::Return] {
        assert!(
            FlowGraph::<Sm83>::verify_fallthrough_paths(
                &[(0x40, op)],
                0x40,
                Sm83::slot,
                (),
                |_, _| None,
                0x41,
                |_, _| Ok::<_, ()>(Exit)
            )
            .is_err()
        );
    }
}
