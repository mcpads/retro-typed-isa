//! Path invariants for code that requires operands to be ready at every use.

use crate::RegisterProfile;
use std::hash::Hash;
use typed_isa_core::{
    FlowGraph, LocatedPoint, PathAction, PathError, PathPolicy, PathRoutes, PathStep,
    StaticSemantics,
};

/// A non-forwarded read of a delayed result. Both indices refer to
/// the original instruction inventory, including across slot edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingRead<L> {
    /// Instruction scheduling the delayed result.
    pub producer: usize,
    /// Instruction which can observe the previous value.
    pub input: usize,
    /// Destination of the pending write, even if untracked.
    pub location: L,
}

pub(crate) fn forwards<S: RegisterProfile>(
    location: &S::Location,
    next: Option<&S::Location>,
    producer: &S::Instruction,
    consumer: &S::Instruction,
) -> bool {
    next == Some(location) && S::forwards(producer, consumer)
}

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
/// delayed write must avoid overlapping storage unless the profile proves
/// forwarding on every relevant edge. This also applies at both successors
/// of a branch slot. A pending result cannot cross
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
        Edges::Routine(PathRoutes {
            policy: PathPolicy::default(),
            local_jumps: &[],
        }),
        visit,
    )
}

pub(crate) enum Edges<'a, P, T> {
    Routine(PathRoutes<'a, P, T>),
    #[cfg(any(
        feature = "allegrex-core",
        feature = "psx-r3000a-core",
        feature = "sh2-core",
        feature = "sh4-core"
    ))]
    Region(typed_isa_core::RegionPaths<'a, P, T>),
}

// Without an explicit register domain, require exact agreement. With a
// domain, never drop an unknown pending location. Retain the producing
// input indices so a safe bypass on one edge cannot excuse another.
pub(crate) fn verify_pending<S: RegisterProfile, T: Clone + Eq, E>(
    code: &[(S::CodeLocation, S::Instruction)],
    entry: S::AnalysisPoint,
    initial: T,
    join: impl Fn(&T, &T) -> Option<T>,
    domain: Option<&[S::Location]>,
    edges: Edges<'_, S::AnalysisPoint, T>,
    visit: impl Fn(PathStep<'_, S>, &mut T) -> Result<PathAction, E>,
) -> Result<(), ReadyPathError<S, E>>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    type State<T> = (T, Vec<usize>);
    let start = (initial, Vec::new());
    let destination = |i: usize| S::delayed(&code[i].1).expect("pending producer");
    let merge = |(a, pending): &State<T>, (b, other): &State<T>| {
        if pending == other {
            return Some((join(a, b)?, pending.clone()));
        }
        let mut union = pending.clone();
        union.extend(other);
        union.sort_unstable();
        union.dedup();
        let first = destination(union[0]);
        if pending.is_empty() || other.is_empty() || union.iter().any(|&i| destination(i) != first)
        {
            let domain = domain?;
            if union.iter().any(|&i| !domain.contains(&destination(i))) {
                return None;
            }
        }
        Some((if a == b { a.clone() } else { join(a, b)? }, union))
    };
    let check = |step: PathStep<'_, S>, (state, pending): &mut State<T>| {
        let next = S::delayed(step.instruction);
        for producer in pending.drain(..) {
            let location = destination(producer);
            if (step.semantics.may_read::<S>(&location) || step.semantics.may_write::<S>(&location))
                && !forwards::<S>(
                    &location,
                    next.as_ref(),
                    &code[producer].1,
                    step.instruction,
                )
            {
                return Err(ReadyError::PendingAccess(location));
            }
        }
        if next.is_some() {
            pending.push(step.index);
        }
        let action = visit(step, state).map_err(ReadyError::Policy)?;
        if action != PathAction::Continue
            && let Some(producer) = pending.pop()
        {
            return Err(ReadyError::PendingBoundary(destination(producer)));
        }
        Ok(action)
    };
    let (routes, exit) = match edges {
        #[cfg(any(
            feature = "allegrex-core",
            feature = "psx-r3000a-core",
            feature = "sh2-core",
            feature = "sh4-core"
        ))]
        Edges::Region(region) => (region.routes, Some(region.exit)),
        Edges::Routine(routes) => (routes, None),
    };
    let PathRoutes {
        policy,
        local_jumps,
    } = routes;
    let refine = |src, dst, state: &mut State<T>| {
        if let Some(update) = policy.refine {
            update(src, dst, &mut state.0);
        }
    };
    let routes = PathRoutes {
        local_jumps,
        policy: PathPolicy {
            indirect: policy.indirect,
            refine: policy.refine.map(|_| &refine as _),
        },
    };
    match exit {
        Some(exit) => FlowGraph::<S>::verify_region_paths(
            code,
            entry,
            S::slot,
            start,
            merge,
            typed_isa_core::RegionPaths { exit, routes },
            check,
        ),
        None => FlowGraph::<S>::verify_paths_with_routes(
            code,
            entry,
            S::slot,
            start,
            merge,
            routes,
            check,
        ),
    }
}
