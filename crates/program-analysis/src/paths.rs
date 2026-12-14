//! Path invariants for code that requires operands to be ready at every use.

use crate::RegisterProfile;
use std::hash::Hash;
use typed_isa_core::{
    FlowGraph, LocatedPoint, PathAction, PathError, PathPolicy, PathRoutes, PathStep,
    StaticSemantics,
};

/// A delayed register hazard or a failure of the routine's own invariant.
#[derive(Debug, thiserror::Error)]
pub enum ReadyError<L, E> {
    /// A read could observe the old value, or a write could conflict with a load.
    #[error("access to pending register {0:?}")]
    PendingAccess(L),
    /// The callee or the caller at an exit could observe an unfinished load.
    #[error("pending register {0:?} across a call or exit")]
    PendingBoundary(L),
    /// The caller's path policy rejected the instruction.
    #[error("{0:#}")]
    Policy(E),
}

/// Failure with the original input index and the profile's register vocabulary.
pub type ReadyPathError<S, E> = PathError<
    <S as StaticSemantics>::SemanticError,
    ReadyError<<S as StaticSemantics>::Location, E>,
>;

/// Check [FlowGraph::verify_paths] with the profile's slot and delayed-write
/// rules. Use this stricter policy only for routines that require all reads
/// to see the latest result. For deliberate reads of old values use
/// [RegisterAnalysis](crate::RegisterAnalysis).
///
/// Start at an entry with no pending register. The instruction following a
/// delayed write must neither read nor write overlapping storage. This also
/// applies at both successors of a branch slot. A pending result cannot cross
/// a summarized call or exit. Require callees to return with no pending result.
/// Incoming pending locations must agree at joins, as must the caller's state.
pub fn verify_ready_paths<S: RegisterProfile, T: Clone + Eq, E>(
    code: &[(S::CodeLocation, S::Instruction)],
    entry: S::AnalysisPoint,
    initial: T,
    visit: impl Fn(PathStep<'_, S>, &mut T) -> Result<PathAction, E>,
) -> Result<(), ReadyPathError<S, E>>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    verify_with_join::<S, _, _>(code, entry, initial, |_, _| None, visit)
}

pub(crate) fn verify_with_join<S: RegisterProfile, T: Clone + Eq, E>(
    code: &[(S::CodeLocation, S::Instruction)],
    entry: S::AnalysisPoint,
    initial: T,
    join: impl Fn(&T, &T) -> Option<T>,
    visit: impl Fn(PathStep<'_, S>, &mut T) -> Result<PathAction, E>,
) -> Result<(), ReadyPathError<S, E>>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    verify_pending::<S, _, _>(
        code,
        entry,
        initial,
        join,
        None,
        PathRoutes {
            policy: PathPolicy::default(),
            local_jumps: &[],
        },
        visit,
    )
}

// Without an explicit register domain, require exact agreement. With a
// domain, use its order for a canonical union and never drop an unknown
// pending location. Every member must be safe at the very next step.
pub(crate) fn verify_pending<S: RegisterProfile, T: Clone + Eq, E>(
    code: &[(S::CodeLocation, S::Instruction)],
    entry: S::AnalysisPoint,
    initial: T,
    join: impl Fn(&T, &T) -> Option<T>,
    domain: Option<&[S::Location]>,
    routes: PathRoutes<'_, S::AnalysisPoint, T>,
    visit: impl Fn(PathStep<'_, S>, &mut T) -> Result<PathAction, E>,
) -> Result<(), ReadyPathError<S, E>>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    let PathRoutes {
        policy,
        local_jumps,
    } = routes;
    let refine = |src, dst, state: &mut (T, Vec<S::Location>)| {
        if let Some(update) = policy.refine {
            update(src, dst, &mut state.0);
        }
    };
    FlowGraph::<S>::verify_paths_with_routes(
        code,
        entry,
        S::slot,
        (initial, Vec::<S::Location>::new()),
        |(a, pending), (b, other)| {
            if pending == other {
                return Some((join(a, b)?, pending.clone()));
            }
            let domain = domain?;
            if pending.iter().chain(other).any(|r| !domain.contains(r)) {
                return None;
            }
            let union = domain
                .iter()
                .filter(|r| pending.contains(r) || other.contains(r))
                .cloned()
                .collect();
            Some((join(a, b)?, union))
        },
        PathRoutes {
            local_jumps,
            policy: PathPolicy {
                indirect: policy.indirect,
                refine: policy.refine.map(|_| &refine as _),
            },
        },
        |step, (state, pending)| {
            for location in pending.drain(..) {
                if step.semantics.may_read::<S>(&location)
                    || step.semantics.may_write::<S>(&location)
                {
                    return Err(ReadyError::PendingAccess(location));
                }
            }
            pending.extend(S::delayed(step.instruction));
            let action = visit(step, state).map_err(ReadyError::Policy)?;
            if action != PathAction::Continue
                && let Some(location) = pending.pop()
            {
                return Err(ReadyError::PendingBoundary(location));
            }
            Ok(action)
        },
    )
}
