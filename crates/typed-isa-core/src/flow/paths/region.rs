use super::{FlowGraph, Input, LocatedPoint, PathAction, PathError, PathRoutes, PathStep, Paths};
use crate::{ControlAction, StaticSemantics};
use std::hash::Hash;

/// The only permitted exit from a checked region. Points include the
/// architectural context, even when two contexts share a code location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionExit<P> {
    /// Fall through from an ordinary instruction outside any slot.
    Fallthrough(P),
    /// Stop at a checked call after its last argument has been supplied.
    /// The callee's return point lies outside the region.
    Call {
        /// The linked owner, even when a slot follows it.
        site: P,
        /// Exact architectural return point, including any slot effects.
        resume: P,
    },
}

impl<P> RegionExit<P> {
    /// The external point whose code and entry conditions remain unchecked.
    pub fn continuation(&self) -> &P {
        match self {
            Self::Fallthrough(next) | Self::Call { resume: next, .. } => next,
        }
    }

    /// Convert both owner and continuation to a chosen profile context.
    pub fn map<Q>(self, point: impl Fn(P) -> Q) -> RegionExit<Q> {
        match self {
            Self::Fallthrough(next) => RegionExit::Fallthrough(point(next)),
            Self::Call { site, resume } => RegionExit::Call {
                site: point(site),
                resume: point(resume),
            },
        }
    }
}

/// A definite boundary and the routes whose destinations the visitor
/// must prove before each transfer. External interfaces are not allowed.
pub struct RegionPaths<'a, P, T> {
    /// One allowed boundary for the entire inventory.
    pub exit: RegionExit<P>,
    /// Interior calls, the final call if present, and local jumps.
    pub routes: PathRoutes<'a, P, T>,
}

impl<S: StaticSemantics> FlowGraph<S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Check all paths in a region with explicit routes and a single
    /// declared exit. Apply the obligations of [Self::verify_paths_with_routes].
    /// Each indirect call requires an exact target. Acknowledge internal
    /// calls with [PathAction::ResumeCall] after applying the summary.
    /// Acknowledge the declared boundary with [PathAction::Exit], after
    /// verifying the final call's inputs when ending at a call. In both
    /// cases perform the check after any executed delay slot.
    ///
    /// This adds no edges to ordinary propagation. The continuation
    /// and any independent entries still require their own checks.
    pub fn verify_region_paths<T: Clone + Eq, E>(
        code: &[Input<S>],
        entry: S::AnalysisPoint,
        admits: impl Fn(&S::Instruction, &S::AnalysisPoint) -> bool,
        initial: T,
        join: impl Fn(&T, &T) -> Option<T>,
        region: RegionPaths<'_, S::AnalysisPoint, T>,
        visit: impl Fn(PathStep<'_, S>, &mut T) -> Result<PathAction, E>,
    ) -> Result<(), PathError<S::SemanticError, E>> {
        Self::check_paths(
            code,
            entry,
            admits,
            initial,
            join,
            Paths::Region(region),
            visit,
        )
    }

    pub(super) fn permits_exit(&self, node: usize, exit: &RegionExit<S::AnalysisPoint>) -> bool {
        if !self.successors[node].is_empty()
            || self.exits[node] != std::slice::from_ref(exit.continuation())
        {
            return false;
        }
        let nodes = self.facts.instructions();
        let owner = self.slot_owner(node);
        match exit {
            RegionExit::Fallthrough(next) => {
                let flow = &nodes[node].semantics.control_flow;
                owner.is_none()
                    && matches!(flow.action, ControlAction::Continue)
                    && flow.delay_slot.is_none()
                    && flow.fallthrough.as_ref() == Some(next)
            }
            RegionExit::Call { site, .. } => {
                let call = &nodes[owner.unwrap_or(node)];
                &call.point == site
                    && call.semantics.control_flow.fallthrough.is_none()
                    && self.disposition(node, None) == Some(PathAction::ResumeCall)
            }
        }
    }
}
