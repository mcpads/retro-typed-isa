use program_analysis::RegisterProfile;
use sh2::{Instruction as H, Sh2};
use sm83::{Instruction as G, Sm83};
use typed_isa_core::{
    FlowError, FlowGraph,
    HandlerExit::{ExceptionReturn, Wait},
    PathAction::*,
    PathError,
};

#[test]
fn handlers_and_subroutines_require_different_returns() {
    for (instruction, handler) in [(G::ReturnFromInterrupt, true), (G::Return, false)] {
        let code = [(0x40, instruction)];
        let routine =
            FlowGraph::<Sm83>::verify_paths(&code, 0x40, Sm83::slot, (), |_, _| Ok::<_, ()>(Exit));
        let interrupt = FlowGraph::<Sm83>::verify_handler_paths(
            &code,
            0x40,
            Sm83::slot,
            (),
            &[(0, ExceptionReturn)],
            |_, _| Ok::<_, ()>(Exit),
        );
        assert_eq!(routine.is_ok(), !handler);
        assert_eq!(interrupt.is_ok(), handler);
    }
}

#[test]
fn an_arm_handler_cannot_discard_the_fallthrough_of_a_conditional_return() {
    use arm7tdmi::{AnalysisPoint, Arm7TdmiArm, ProcessorMode, decode_arm_bytes};
    // SUBS pc, lr, #4 restores status. Its NE form can instead fall through.
    let irq = AnalysisPoint::arm(0x18, ProcessorMode::Irq);
    let check = |word: u32| {
        let op = decode_arm_bytes(&word.to_le_bytes()).unwrap();
        FlowGraph::<Arm7TdmiArm>::verify_handler_paths(
            &[(0x18, op)],
            irq,
            |_, _| false,
            (),
            &[(0, ExceptionReturn)],
            |_, _| Ok::<_, ()>(Exit),
        )
    };
    check(0xe25e_f004).unwrap();
    assert!(matches!(check(0x125e_f004), Err(PathError::Unsupported(0))));
    assert!(matches!(check(0xe24e_f004), Err(PathError::Unsupported(0))));
}

#[test]
fn sh4_return_slot_uses_the_restored_status_context() {
    use sh4::{AnalysisPoint, FloatBank, GeneralRegisterBank as Bank, Instruction as I, Sh4Pr0Sz0};
    let point = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(0, Bank::Primary, FloatBank::Primary);
    FlowGraph::<Sh4Pr0Sz0>::verify_handler_paths(
        &[(0, I::Rte), (2, I::Nop)],
        point,
        |op, _| *op == I::Nop,
        (),
        &[(0, ExceptionReturn)],
        |step, _| match (step.slot_owner, step.point.general_bank) {
            (None, Bank::Primary) => Ok(Continue),
            (Some(0), Bank::Unknown) => Ok(Exit),
            _ => Err("unexpected register bank at return"),
        },
    )
    .unwrap();
}

#[test]
fn handler_calls_and_returns_complete_only_after_their_slots() {
    // Owner indices differ from discovery order. The call target is external.
    let code = [
        (6, H::Nop),
        (4, H::Rte),
        (0, H::Bsr { disp: 8 }),
        (2, H::Nop),
    ];
    let check = |exit, acknowledge| {
        FlowGraph::<Sh2>::verify_handler_paths(
            &code,
            0,
            Sh2::slot,
            false,
            &[(exit, ExceptionReturn)],
            |step, called| match (step.index, step.slot_owner, step.successors) {
                (2, None, [3]) if !*called => Ok(Continue),
                (3, Some(2), [1]) => {
                    *called = true;
                    Ok(ResumeCall)
                }
                (1, None, [0]) if *called => Ok(Continue),
                (0, Some(1), []) => Ok(acknowledge),
                _ => Err("unexpected handler step"),
            },
        )
    };
    check(1, Exit).unwrap();
    assert!(matches!(check(0, Exit), Err(PathError::Unsupported(0))));
    assert!(matches!(
        check(1, Continue),
        Err(PathError::Action(0, Exit))
    ));

    let missing = FlowGraph::<Sh2>::verify_handler_paths(
        &code[1..],
        0,
        Sh2::slot,
        (),
        &[(0, ExceptionReturn)],
        |_, _| Ok::<_, ()>(Exit),
    );
    assert!(matches!(
        missing,
        Err(PathError::Flow(FlowError::MissingSlot(0)))
    ));
}

#[test]
fn a_wait_needs_an_exact_external_resume_and_a_separate_return_path() {
    let code = [
        (0, H::Bt { disp: 2 }), // taken to 8, otherwise wait at 2
        (2, H::Sleep),
        (8, H::Rte),
        (10, H::Nop),
    ];
    let check = |code: &[(u32, H)], exits: &[_]| {
        FlowGraph::<Sh2>::verify_handler_paths(code, 0, Sh2::slot, (), exits, |step, _| {
            Ok::<_, ()>(if step.successors.is_empty() {
                Exit
            } else {
                Continue
            })
        })
    };
    let ret = (2, ExceptionReturn);
    let wait = (1, Wait { resume: 4 });
    check(&code, &[ret, wait]).unwrap();
    for exits in [
        &[ret][..],
        &[wait],
        &[ret, wait, wait],
        &[ret, wait, (9, ExceptionReturn)],
        &[ret, (1, Wait { resume: 6 })],
    ] {
        assert!(check(&code, exits).is_err());
    }
    let local = [
        (0, H::Bt { disp: 0 }),
        (2, H::Sleep),
        (4, H::Rte),
        (6, H::Nop),
    ];
    assert!(matches!(
        check(&local, &[ret, wait]),
        Err(PathError::Unsupported(1))
    ));
    let mut trap = code;
    trap[1].1 = H::Trapa { imm: 0 };
    assert!(matches!(
        check(&trap, &[ret, wait]),
        Err(PathError::Unsupported(1))
    ));
}
