//! Check the effects of an insertion against the original continuation.
//! Derive writes from the fragment, never from a caller's clobber list.
//! Use the structural graph even if some flags have known values: the
//! proposed insertion could itself invalidate a branch decision.
use super::GuardedProfile;
use crate::RegisterAnalysis;
use std::hash::Hash;
use typed_isa_core::{AccessKind, ControlAction, LocatedPoint, StorageRelation};

/// A rejected insertion. Fragment indices start at zero.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScratchError<L> {
    /// No instruction at the requested structural graph index.
    #[error("no graph instruction at index {0}")]
    MissingSite(usize),
    /// The fragment would separate a delayed transfer from its slot.
    #[error("graph instruction {0} is a delay slot")]
    DelaySlot(usize),
    /// The instruction could not encode or supply placed facts.
    #[error("invalid inserted instruction {0}")]
    InvalidInstruction(usize),
    /// The fragment must only use immediate writes and sequential control.
    #[error("inserted instruction {0} is not a straight-line operation")]
    NotSequential(usize),
    /// Access outside the supported register and flag set.
    #[error("inserted instruction {0} accesses unsupported storage {1:?}")]
    Unsupported(usize, L),
    /// The continuation may observe this location before replacing it.
    #[error("inserted instruction {0} may overwrite live storage {1:?}")]
    Live(usize, L),
}

impl<S: GuardedProfile> RegisterAnalysis<S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Check register and flag clobbers of a straight-line insertion before
    /// a graph index. The existing instruction at the site still executes.
    /// The profile must recognize every access as an integer register or
    /// flag. No load, store, control transfer or delay slot is admitted.
    /// MOS admits registers and NZCV. SuperH admits general registers and T.
    /// Output declarations cannot authorize a mode or bank switch.
    ///
    /// Only exact `outputs` may overwrite live storage. Return true from
    /// `external` whenever a known external successor might use the location.
    /// Opaque exits demand all locations. Checks every structural edge, even
    /// one ruled out by the original inputs. Conditional writes count.
    ///
    /// This does not prove value equivalence, preservation by a save/restore
    /// pair, relocation, address capacity, or the safety of other entries.
    /// Recheck placement and the modified image separately.
    pub fn verify_scratch_before(
        &self,
        index: usize,
        fragment: &[S::Instruction],
        outputs: &[S::Location],
        external: impl Fn(&S::AnalysisPoint, &S::Location) -> bool,
    ) -> Result<(), ScratchError<S::Location>> {
        use ScratchError::*;
        let graph = self.graph();
        let item = graph
            .facts()
            .instructions()
            .get(index)
            .ok_or(MissingSite(index))?;
        if graph.slot_owner(index).is_some() {
            return Err(DelaySlot(index));
        }
        let mut at = item.point.clone();
        let mut checked = Vec::new();
        for (step, ins) in fragment.iter().enumerate() {
            S::encode_one(ins, &at.code_location()).map_err(|_| InvalidInstruction(step))?;
            let facts = S::semantics(ins, &at).map_err(|_| InvalidInstruction(step))?;
            let flow = facts.control_flow;
            if !matches!(flow.action, ControlAction::Continue)
                || flow.delay_slot.is_some()
                || S::delayed(ins).is_some()
            {
                return Err(NotSequential(step));
            }
            at = flow.fallthrough.ok_or(NotSequential(step))?;
            for access in facts.location_accesses {
                let l = access.location;
                if !S::scratch_location(&l) || S::storage_relation(&l, &l) != StorageRelation::Same
                {
                    return Err(Unsupported(step, l));
                }
                if access.kind != AccessKind::Write || checked.contains(&l) {
                    continue;
                }
                if !outputs
                    .iter()
                    .any(|out| S::storage_relation(&l, out) == StorageRelation::Same)
                    && graph.live_in(&l, |exit| external(exit, &l))[index]
                {
                    return Err(Live(step, l));
                }
                checked.push(l);
            }
        }
        Ok(())
    }
}
