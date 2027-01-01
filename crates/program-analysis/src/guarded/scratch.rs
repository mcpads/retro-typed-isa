//! Check the effects of an insertion against the original continuation.
//! Derive writes from the fragment, never from a caller's clobber list.
//! Use the structural graph even if some flags have known values: the
//! proposed insertion could itself invalidate a branch decision.
use super::GuardedProfile;
use crate::RegisterAnalysis;
use std::{collections::BTreeSet, hash::Hash};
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
    /// Even a NOP could make a delayed result visible to the old site.
    #[error("graph instruction {site} can see an old {location:?} from producer {producer}")]
    Pending {
        /// Graph index of the original continuation.
        site: usize,
        /// Graph index of the delayed write.
        producer: usize,
        /// Register updated after the next instruction's reads.
        location: L,
    },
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
    /// HuC6280 permits the implicit reset of an already clear T. An
    /// insertion may not consume SET or change an MPR.
    /// MOS admits registers and NZCV. SuperH admits general registers and T.
    /// MIPS admits general registers. A nonempty insertion requires no
    /// pending result on any incoming edge, including untracked registers.
    /// An old value observed during the load delay is live before the load.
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
        if !fragment.is_empty()
            && let Some((producer, location)) = self.pending(index).next()
        {
            return Err(Pending {
                site: index,
                producer,
                location: location.clone(),
            });
        }
        let mut at = item.point.clone();
        let mut checked = Vec::new();
        // Each instruction can schedule at most one delayed result.
        // PendingRead uses inventory indices, unlike the liveness query.
        let observed: BTreeSet<_> = self.pending_reads().iter().map(|r| r.producer).collect();
        for (step, ins) in fragment.iter().enumerate() {
            S::with_instruction_bytes(ins, &at.code_location(), |_| ())
                .map_err(|_| InvalidInstruction(step))?;
            let facts = S::semantics(ins, &at).map_err(|_| InvalidInstruction(step))?;
            let flow = facts.control_flow;
            // A statically false branch-likely can fold to Continue
            // with no slot while still skipping the next encoded word.
            if S::register_branch(ins)
                || !matches!(flow.action, ControlAction::Continue)
                || flow.delay_slot.is_some()
                || S::delayed(ins).is_some()
            {
                return Err(NotSequential(step));
            }
            let next = flow.fallthrough.ok_or(NotSequential(step))?;
            for access in facts.location_accesses {
                let l = access.location;
                if S::fixed_context(&l, &at, &next) {
                    continue;
                }
                if !S::scratch_location(&l) || S::storage_relation(&l, &l) != StorageRelation::Same
                {
                    return Err(Unsupported(step, l));
                }
                if access.kind != AccessKind::Write || checked.contains(&l) {
                    continue;
                }
                let old_read = |i| {
                    self.delayed_write(i) == Some(&l)
                        && (observed.contains(&graph.input_index(i).unwrap())
                            || graph
                                .external_successors(i)
                                .unwrap()
                                .iter()
                                .any(|p| external(p, &l)))
                };
                if !outputs
                    .iter()
                    .any(|out| S::storage_relation(&l, out) == StorageRelation::Same)
                    && graph.live_in_with_reads(&l, |exit| external(exit, &l), old_read)[index]
                {
                    return Err(Live(step, l));
                }
                checked.push(l);
            }
            at = next;
        }
        Ok(())
    }
}
