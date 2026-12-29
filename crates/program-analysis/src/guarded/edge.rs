//! Classify edges by their role before comparing destination addresses.
//! A likely branch can skip its slot even when both arms have the same PC.
use super::Key;
use typed_isa_core::{DelaySlotExecution, LocatedPoint};

#[derive(Clone, Copy)]
pub(super) enum Edge {
    Direct,
    Slot(DelaySlotExecution),
    Bypass(bool),
    LinkMiss,
}

impl Edge {
    pub(super) fn new(
        execution: Option<DelaySlotExecution>,
        from_slot: bool,
        to_slot: bool,
        link: bool,
    ) -> Self {
        use DelaySlotExecution::*;
        if from_slot {
            return if link { Self::LinkMiss } else { Self::Direct };
        }
        match execution {
            Some(kind) if to_slot => Self::Slot(kind),
            Some(WhenTransferOccurs) => Self::Bypass(false),
            Some(WhenFallthroughOccurs) => Self::Bypass(true),
            _ => Self::Direct,
        }
    }
}

impl Key {
    pub(super) fn successor<P: LocatedPoint>(
        self,
        flags: u8,
        branch: Option<bool>,
        edge: Edge,
        target: Option<&P>,
        fallthrough: Option<&P>,
        destination: &P,
    ) -> Option<Key> {
        use DelaySlotExecution::*;
        let next = Key {
            flags,
            pending: None,
        };
        match edge {
            Edge::Slot(execution) => {
                let pending = match execution {
                    Always => branch,
                    WhenTransferOccurs if branch != Some(false) => Some(true),
                    WhenFallthroughOccurs if branch != Some(true) => Some(false),
                    _ => return None,
                };
                return Some(Key { flags, pending });
            }
            Edge::Bypass(taken) => return (branch != Some(!taken)).then_some(next),
            // No return or callee edge is available. The fallthrough
            // belongs only to a branch which did not call.
            Edge::LinkMiss => return (self.pending != Some(true)).then_some(next),
            Edge::Direct => {}
        }
        // A slot can establish a new processor context (e.g. SH-4 FPSCR).
        // Match the role by code location and keep the composed graph point.
        let address = destination.code_location();
        let direct = target.is_some_and(|p| p.code_location() == address);
        let sequential = fallthrough.is_some_and(|p| p.code_location() == address);
        match self.pending.or(branch) {
            Some(true) if sequential && !direct => None,
            Some(false) if direct && !sequential => None,
            _ => Some(next),
        }
    }
}
