//! Queries derived exclusively from the shared control and access facts.

use crate::{
    AccessKind, AccessOccurrence, ControlAction, ControlBoundary, ControlFlow, ControlTarget,
    DirectControlKind, InstructionSemantics, LocationAccess, StaticSemantics, StorageRelation,
};

impl<P, I, B> ControlFlow<P, I, B> {
    /// Whether this instruction takes its trap whenever it executes.
    /// Ordinary fallthrough provides a non-trapping path. Resumption
    /// after an exception handler does not.
    pub fn trap_occurrence(&self) -> Option<AccessOccurrence> {
        if !matches!(
            self.action,
            ControlAction::Boundary(ControlBoundary::Trap { .. })
        ) {
            return None;
        }
        Some(if self.fallthrough.is_some() {
            AccessOccurrence::Conditional
        } else {
            AccessOccurrence::Always
        })
    }
}

impl<P, I, B> ControlAction<P, I, B> {
    /// Borrow the target of a direct transfer or call. Trap and exit targets
    /// belong to their respective boundaries and are excluded.
    pub fn direct_transfer(&self) -> Option<(&P, DirectControlKind)> {
        match self {
            Self::Transfer {
                target: ControlTarget::Direct(target),
            } => Some((target, DirectControlKind::Transfer)),
            Self::LinkedTransfer {
                target: ControlTarget::Direct(target),
                ..
            } => Some((target, DirectControlKind::LinkedTransfer)),
            _ => None,
        }
    }
}

impl<L> LocationAccess<L> {
    /// Check direction and possible overlap, retaining conditional accesses
    /// and treating unknown aliasing conservatively.
    pub fn may_access<S: StaticSemantics<Location = L>>(
        &self,
        kind: AccessKind,
        location: &L,
    ) -> bool {
        self.kind == kind
            && S::storage_relation(&self.location, location) != StorageRelation::Disjoint
    }
}

impl<P, I, B, L, R> InstructionSemantics<P, I, B, L, R> {
    /// Could any read touch this location under the profile's alias rules?
    pub fn may_read<S: StaticSemantics<Location = L>>(&self, location: &L) -> bool {
        self.location_accesses
            .iter()
            .any(|a| a.may_access::<S>(AccessKind::Read, location))
    }

    /// Could any write touch this location under the profile's alias rules?
    pub fn may_write<S: StaticSemantics<Location = L>>(&self, location: &L) -> bool {
        self.location_accesses
            .iter()
            .any(|a| a.may_access::<S>(AccessKind::Write, location))
    }
}
