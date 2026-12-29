//! Partition outgoing paths before composing the slot's state transition.
use crate::{ControlFlow, DelaySlotExecution, DirectControlKind};

/// Leave bypasses at the owner and return the known successors of the
/// executed slot. The owner passes its opaque exit to the slot separately.
pub(super) fn destinations<P: Clone, I, B>(
    flow: &ControlFlow<P, I, B>,
    execution: DelaySlotExecution,
    blocked: bool,
    next: &mut Vec<P>,
) -> Option<Vec<P>> {
    use DelaySlotExecution::*;
    if execution == Always {
        if blocked {
            // The non-calling arm is an explicit fallthrough, even if its
            // point coincides with the callee or the return site.
            next.clear();
            if let Some((_, DirectControlKind::LinkedTransfer)) = flow.action.direct_transfer()
                && let Some(fall) = &flow.fallthrough
            {
                next.push(fall.clone());
            }
        }
        // Unblocked paths can include a resolved jump or a call resume.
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
    Some(if blocked {
        Vec::new()
    } else {
        vec![through.clone()]
    })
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
        assert!(executed.is_empty());

        let mut owner = vec![fall, callee];
        let executed = destinations(&flow, Always, true, &mut owner).unwrap();
        assert!(owner.is_empty());
        assert!(executed.len() == 1 && executed[0] == fall);

        flow.fallthrough = None;
        let mut owner = vec![callee];
        let executed = destinations(&flow, Always, true, &mut owner).unwrap();
        assert!(owner.is_empty() && executed.is_empty());
        let mut next = vec![resume];
        assert!(destinations(&flow, WhenTransferOccurs, false, &mut next).is_none());
        let executed = destinations(&flow, Always, false, &mut next).unwrap();
        assert!(next.is_empty());
        assert!(executed.len() == 1 && executed[0] == resume);
    }
}
