//! Compare the delayed-branch constructor to each feasible execution.
//! An inactive slot is absent. A slot on every feasible path is mandatory.
use typed_isa_core::{
    ControlAction, ControlFlow, ControlTarget, DelaySlot, DelaySlotExecution as On,
};

fn runs(policy: On, taken: bool) -> bool {
    match policy {
        On::Always => true,
        On::WhenTransferOccurs => taken,
        On::WhenFallthroughOccurs => !taken,
    }
}

#[kani::proof]
#[kani::unwind(4)]
fn outcomes() {
    let target: u64 = kani::any();
    let next: u64 = kani::any();
    let point: u64 = kani::any();
    let link: Option<u64> = kani::any();
    let taken: Option<bool> = kani::any();
    let execution = if kani::any() {
        On::Always
    } else if kani::any() {
        On::WhenTransferOccurs
    } else {
        On::WhenFallthroughOccurs
    };
    let actual: ControlFlow<_, (), ()> =
        ControlFlow::delayed_branch(target, link, DelaySlot { point, execution }, next, taken);

    let mut jump = false;
    let mut sequential = false;
    let mut executes = false;
    let mut skips = false;
    for direction in [false, true] {
        if taken.is_some_and(|t| t != direction) {
            continue;
        }
        jump |= direction;
        sequential |= !direction;
        let active = runs(execution, direction);
        executes |= active;
        skips |= !active;
        assert_eq!(
            actual
                .delay_slot
                .as_ref()
                .is_some_and(|s| runs(s.execution, direction)),
            active
        );
    }
    assert_eq!(actual.fallthrough, sequential.then_some(next));
    assert_eq!(
        actual.delay_slot.as_ref().map(|s| s.point),
        executes.then_some(point)
    );
    if let Some(slot) = actual.delay_slot {
        assert_eq!(slot.execution == On::Always, !skips);
    }
    match actual.action {
        ControlAction::Continue => assert!(!jump),
        ControlAction::Transfer {
            target: ControlTarget::Direct(t),
        } => assert!(jump && t == target && link.is_none()),
        ControlAction::LinkedTransfer {
            target: ControlTarget::Direct(t),
            return_site,
        } => assert!(jump && t == target && link == Some(return_site)),
        _ => panic!("expected a direct branch or continuation"),
    }
}
