use program_analysis::RegisterProfile;
use sh2::{Instruction as H, Sh2};
use typed_isa_core::{FlowGraph, PathAction::*, PathError};

#[test]
fn call_boundary_binds_the_owner_the_slot_and_the_external_resume_point() {
    use typed_isa_core::{IndirectCall, PathPolicy, PathRoutes, RegionExit::*, RegionPaths};
    // Reversed inventory. The first call must resume at the second
    // owner. Only the second slot may leave the graph.
    let code = [
        (6, H::Nop),
        (
            4,
            H::Jsr {
                rm: sh2::Register::R3,
            },
        ),
        (2, H::Nop),
        (
            0,
            H::Jsr {
                rm: sh2::Register::R3,
            },
        ),
    ];
    let targets = [
        (3, IndirectCall::Target(0x40)),
        (1, IndirectCall::Target(0x42)),
    ];
    let check = |code: &[(u32, H)], indirect: &[(usize, IndirectCall<u32>)], exit, last| {
        FlowGraph::<Sh2>::verify_region_paths(
            code,
            0,
            Sh2::slot,
            false,
            |_, _| None,
            RegionPaths {
                exit,
                routes: PathRoutes {
                    policy: PathPolicy {
                        indirect,
                        refine: None,
                    },
                    local_jumps: &[],
                },
            },
            |step, returned| match (step.index, step.slot_owner, step.successors) {
                (3, None, [2]) if !*returned => Ok(Continue),
                (2, Some(3), [1]) => {
                    *returned = true;
                    Ok(ResumeCall)
                }
                (1, None, [0]) if *returned => Ok(Continue),
                (0, Some(1), []) => Ok(last),
                _ => Err("bad control edge"),
            },
        )
    };
    let end = Call { site: 4, resume: 8 };
    check(&code, &targets, end, Exit).unwrap();
    for wrong in [
        Fallthrough(8),
        Call { site: 6, resume: 8 },
        Call {
            site: 4,
            resume: 10,
        },
        Call { site: 0, resume: 4 },
    ] {
        assert!(check(&code, &targets, wrong, Exit).is_err());
    }
    assert!(matches!(
        check(&code, &targets, end, ResumeCall),
        Err(PathError::Action(0, Exit))
    ));
    assert!(check(&code, &targets[..1], end, Exit).is_err());
    assert!(check(&code, &targets[1..], end, Exit).is_err());
    assert!(check(&code, &[targets[0], (1, IndirectCall::External)], end, Exit).is_err());
    let shifted = [(2, targets[0].1), (0, targets[1].1)];
    assert!(matches!(
        check(&code[1..], &shifted, end, Exit),
        Err(PathError::Flow(typed_isa_core::FlowError::MissingSlot(0)))
    ));
    let mut unsafe_slot = code;
    unsafe_slot[0].1 = H::Rts;
    assert!(check(&unsafe_slot, &targets, end, Exit).is_err());
}

#[test]
fn a_slotless_call_can_end_a_region_but_no_branch_may_escape_it() {
    use sm83::{Condition, Instruction as I, Sm83};
    use typed_isa_core::{PathPolicy, PathRoutes, RegionExit::Call, RegionPaths};
    let check = |code: &[(u16, I)], site, resume| {
        FlowGraph::<Sm83>::verify_region_paths(
            code,
            0,
            Sm83::slot,
            (),
            |_, _| None,
            RegionPaths {
                exit: Call { site, resume },
                routes: PathRoutes {
                    policy: PathPolicy::default(),
                    local_jumps: &[],
                },
            },
            |s, _| {
                Ok::<_, ()>(if s.successors.is_empty() {
                    Exit
                } else {
                    Continue
                })
            },
        )
    };
    check(&[(0, I::Call(32))], 0, 3).unwrap();
    for op in [I::Jump(3), I::CallIf(Condition::Z, 32), I::Call(0)] {
        assert!(check(&[(0, op)], 0, 3).is_err());
    }
    assert!(check(&[(0, I::JumpIf(Condition::Z, 6)), (3, I::Call(32))], 3, 6).is_err());
    assert!(check(&[(0, I::Call(32)), (3, I::Return)], 0, 3).is_err());
}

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
