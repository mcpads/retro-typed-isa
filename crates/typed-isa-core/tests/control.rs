use typed_isa_core::{ControlAction, ControlBoundary, ControlTarget};

#[test]
fn direct_handlers_and_profile_exits_are_not_ordinary_branches() {
    let target = Some(ControlTarget::<_, ()>::Direct(0x1000_u32));
    for boundary in [
        ControlBoundary::Trap {
            kind: (),
            target: target.clone(),
            resume: Some(4),
        },
        ControlBoundary::ProfileExit { kind: (), target },
    ] {
        assert!(
            ControlAction::Boundary(boundary)
                .direct_transfer()
                .is_none()
        );
    }
}

#[test]
fn a_slot_is_present_exactly_on_the_paths_that_execute_it() {
    use typed_isa_core::{ControlFlow, DelaySlot, DelaySlotExecution::*};
    for (execution, yes, no) in [
        (Always, true, true),
        (WhenTransferOccurs, true, false),
        (WhenFallthroughOccurs, false, true),
    ] {
        let slot = |execution| DelaySlot {
            point: 4,
            execution,
        };
        let flow = |taken| {
            ControlFlow::<_, (), ()>::delayed_branch(20, Some(8), slot(execution), 8, taken)
        };
        let either = flow(None);
        assert_eq!(either.delay_slot, Some(slot(execution)));
        assert_eq!(either.fallthrough, Some(8));
        let taken = flow(Some(true));
        assert_eq!(taken.delay_slot, yes.then_some(slot(Always)));
        assert_eq!(taken.fallthrough, None);
        assert_eq!(taken.action, either.action);
        let skipped = flow(Some(false));
        assert_eq!(skipped.action, ControlAction::Continue);
        assert_eq!(skipped.delay_slot, no.then_some(slot(Always)));
        assert_eq!(skipped.fallthrough, Some(8));
    }
}

#[test]
fn ordinary_fallthrough_and_handler_resume_have_distinct_meanings() {
    use typed_isa_core::{AccessOccurrence as O, ControlFlow};
    let mut flow: ControlFlow<u32, (), ()> = ControlFlow {
        action: ControlAction::Boundary(ControlBoundary::Trap {
            kind: (),
            target: None,
            resume: Some(4),
        }),
        fallthrough: None,
        delay_slot: None,
    };
    assert_eq!(flow.trap_occurrence(), Some(O::Always));
    flow.fallthrough = Some(4);
    assert_eq!(flow.trap_occurrence(), Some(O::Conditional));
    flow.action = ControlAction::Continue;
    assert_eq!(flow.trap_occurrence(), None);
}
