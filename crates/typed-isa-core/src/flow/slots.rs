//! Partition outgoing paths before composing the slot's state transition.
use crate::{ControlFlow, DelaySlotExecution};

/// Leave bypasses at the owner. Move executed paths to the slot even
/// when both outcomes have the same destination. Only the calling arm
/// of a conditional link may carry an opaque exit.
pub(super) fn destinations<P: Clone, I, B>(
    flow: &ControlFlow<P, I, B>,
    execution: DelaySlotExecution,
    blocked: bool,
    next: &mut Vec<P>,
) -> Option<Vec<P>> {
    use DelaySlotExecution::*;
    if execution == Always {
        // These can already include a resolved jump or a call resume.
        return Some(std::mem::take(next));
    }
    let fall = flow.fallthrough.as_ref()?;
    let (taken, _) = flow.action.direct_transfer()?;
    let (through, bypass) = match execution {
        WhenTransferOccurs => (taken, fall),
        WhenFallthroughOccurs if !blocked => (fall, taken),
        _ => return None,
    };
    next.clear();
    next.push(bypass.clone());
    Some(vec![through.clone()])
}

#[cfg(kani)]
mod proofs {
    use super::*;
    use crate::{ControlAction, ControlTarget, DelaySlot};

    #[kani::proof]
    #[kani::unwind(4)]
    fn arms() {
        use DelaySlotExecution::*;
        let [fall, taken]: [u32; 2] = kani::any();
        let condition: bool = kani::any();
        let execution =
            [Always, WhenTransferOccurs, WhenFallthroughOccurs][usize::from(kani::any::<u8>() % 3)];
        let flow: ControlFlow<_, (), ()> = ControlFlow {
            action: ControlAction::Transfer {
                target: ControlTarget::Direct(taken),
            },
            fallthrough: Some(fall),
            delay_slot: Some(DelaySlot {
                point: 0,
                execution,
            }),
        };
        let mut bypass = vec![fall, taken];
        let through = destinations(&flow, execution, false, &mut bypass).unwrap();
        // Classify an arbitrary concrete outcome independently of the
        // implementation's choice of vectors. No inequality of PCs is assumed.
        let executes = execution == Always
            || (condition && execution == WhenTransferOccurs)
            || (!condition && execution == WhenFallthroughOccurs);
        let target = if condition { taken } else { fall };
        let path = if executes { &through } else { &bypass };
        assert!(path.contains(&target));
        assert_eq!(through.len() + bypass.len(), 2);
        assert_eq!(bypass.len(), usize::from(execution != Always));
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn opaque_link_and_resume() {
        use DelaySlotExecution::*;
        let [fall, callee, resume]: [u32; 3] = kani::any();
        let mut flow: ControlFlow<_, (), ()> = ControlFlow {
            action: ControlAction::LinkedTransfer {
                target: ControlTarget::Direct(callee),
                return_site: resume,
            },
            fallthrough: Some(fall),
            delay_slot: Some(DelaySlot {
                point: 0,
                execution: WhenTransferOccurs,
            }),
        };
        let mut owner = vec![fall, callee];
        assert!(destinations(&flow, WhenFallthroughOccurs, true, &mut owner).is_none());
        let executed = destinations(&flow, WhenTransferOccurs, true, &mut owner).unwrap();
        assert!(owner.len() == 1 && owner[0] == fall);
        assert!(executed.len() == 1 && executed[0] == callee);

        flow.fallthrough = None;
        let mut next = vec![resume];
        assert!(destinations(&flow, WhenTransferOccurs, false, &mut next).is_none());
        let executed = destinations(&flow, Always, false, &mut next).unwrap();
        assert!(next.is_empty());
        assert!(executed.len() == 1 && executed[0] == resume);
    }
}
