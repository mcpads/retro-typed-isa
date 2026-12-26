//! Path invariants on routines, handlers and regions with explicit call summaries.

use super::{Calls, FlowError, FlowGraph, Input};
use crate::{
    ControlAction, ControlBoundary, ControlTarget, LocatedPoint, ProfileSemantics, StaticSemantics,
};
use std::{collections::VecDeque, fmt, hash::Hash};

mod profile;
pub use profile::PathProfile;
use profile::Selector;

/// Required evidence for a register-indirect linked owner. Neither case
/// supplies an edge to normal graph or liveness queries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndirectCall<P> {
    /// Prove the sampled address is exactly this point outside the body.
    Target(P),
    /// Check an explicit external interface for all possible targets.
    /// The policy must justify that the call returns from outside the body.
    External,
}

type EdgeRefinement<'a, T> = dyn Fn(usize, usize, &mut T) + 'a;

/// Optional call interfaces and edge-specific facts for
/// [FlowGraph::verify_paths_with_policy].
pub struct PathPolicy<'a, P, T> {
    /// Each indirect linked owner can have one policy, by input index.
    pub indirect: &'a [(usize, IndirectCall<P>)],
    /// Refine an independent state for each (source, destination) pair
    /// before its join. Both are original input indices. A skipped slot
    /// gives a direct edge from owner to destination. An executed slot
    /// has its own outgoing edge to each destination it serves. This
    /// transfer must be monotone, deterministic and valid for every
    /// represented path. It cannot suppress a successor.
    pub refine: Option<&'a EdgeRefinement<'a, T>>,
}

impl<P, T> Default for PathPolicy<'_, P, T> {
    fn default() -> Self {
        Self {
            indirect: &[],
            refine: None,
        }
    }
}

/// An opt-in set of edges for [FlowGraph::verify_paths_with_routes].
pub struct PathRoutes<'a, P, T> {
    /// Linked calls and optional branch refinements.
    pub policy: PathPolicy<'a, P, T>,
    /// Unique pairs of (original input index, proposed local destination).
    /// Prove each exact point before the owner's slot, on every visit.
    pub local_jumps: &'a [(usize, P)],
}

/// An allowed boundary of [FlowGraph::verify_handler_paths].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandlerExit<P> {
    /// A dedicated, unconditional exception return. Check the frame at the owner.
    ExceptionReturn,
    /// End the proof at a wait. Its continuation needs an independent check.
    Wait {
        /// Exact architectural point outside the handler inventory.
        resume: P,
    },
}

enum Paths<'a, S: StaticSemantics, T> {
    Routine(PathRoutes<'a, S::AnalysisPoint, T>),
    Profiles(&'a Selector<'a, S>),
    Handler(&'a [(usize, HandlerExit<S::AnalysisPoint>)]),
    Fallthrough(S::AnalysisPoint),
}

/// Disposition *after* an instruction. A delayed transfer continues
/// to its slot and directly to any destination that skips it. The slot
/// acknowledges the action on the path where it executes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathAction {
    /// All ordinary successors, including both arms of a conditional branch.
    Continue,
    /// The policy has checked an unconditional external call and
    /// applied the callee's assumed effects to the state at the return site.
    /// This includes preservation of required post-slot profile context.
    ResumeCall,
    /// The policy has verified an allowed exit, including any mandatory slot.
    Exit,
}

/// One instruction and its control context. All indices refer to the input
/// inventory, even when the entry is in the middle or a branch runs backwards.
pub struct PathStep<'a, S: StaticSemantics> {
    /// Position in the caller's instruction inventory.
    pub index: usize,
    /// Typed instruction being checked, including when this is a slot.
    pub instruction: &'a S::Instruction,
    /// Propagated architectural point of the instruction.
    pub point: &'a S::AnalysisPoint,
    /// Standalone facts at this point.
    pub semantics: &'a ProfileSemantics<S>,
    /// Input index of the transfer that owns this slot, if any.
    pub slot_owner: Option<usize>,
    /// All next inputs after this step, including a local return site
    /// when the policy must supply a call summary.
    pub successors: &'a [usize],
}

/// Failure to establish a path invariant. Indices refer to the input.
#[derive(Debug)]
pub enum PathError<F, E> {
    /// Invalid instruction inventory, context or slot.
    Flow(FlowError<F>),
    /// No path from the entry reaches this input.
    Unreachable(usize),
    /// Instruction cannot be encoded at this point.
    Encoding(usize),
    /// At least one known successor falls outside the inventory.
    Outside(usize),
    /// Lost profile, unsupported call or other unmodeled control boundary.
    Unsupported(usize),
    /// The policy did not acknowledge the required action at this input.
    Action(usize, PathAction),
    /// The policy rejected this input.
    Rejected(usize, E),
    /// Incoming states disagree at this input, including on a backedge.
    Conflict(usize),
    /// This input cannot reach any approved exit.
    NoExit(usize),
}

impl<F: fmt::Display, E: fmt::Display> fmt::Display for PathError<F, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Flow(e) => e.fmt(f),
            Self::Unreachable(i) => write!(f, "unreachable input {i}"),
            Self::Encoding(i) => write!(f, "invalid encoding at input {i}"),
            Self::Outside(i) => write!(f, "successor outside routine at input {i}"),
            Self::Unsupported(i) => write!(f, "unsupported boundary at input {i}"),
            Self::Action(i, action) => write!(f, "expected {action:?} at input {i}"),
            Self::Rejected(i, e) => write!(f, "path rejected at input {i}: {e:#}"),
            Self::Conflict(i) => write!(f, "conflicting incoming states at input {i}"),
            Self::NoExit(i) => write!(f, "no path to an approved exit from input {i}"),
        }
    }
}

impl<F: std::error::Error + 'static, E: fmt::Debug + fmt::Display> std::error::Error
    for PathError<F, E>
{
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Flow(error) => Some(error),
            _ => None,
        }
    }
}

impl<S: StaticSemantics> FlowGraph<S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Check one invariant over an entire routine. Supply exact instruction
    /// starts, entry context and the slot policy of [Self::propagate_with_slots].
    /// Every instruction must be reachable, encodable and able to reach an exit.
    ///
    /// `visit` checks the current instruction, updates its incoming proof state
    /// and declares the action after that instruction. It must be deterministic.
    /// Include every relevant fact in state equality. Each join and backedge
    /// must agree exactly, including with the initial state on re-entry.
    /// Equal arrivals reuse the result. Cycles need an exit path, but the
    /// check does not establish termination.
    ///
    /// Only unconditional direct calls outside the inventory can resume, at
    /// their architectural return sites within the routine. At each such call
    /// (after any slot), check the target and summarize its effects explicitly
    /// with [PathAction::ResumeCall]. The caller owns physical aliases, ABI
    /// assumptions, delayed results and exact exit contracts. An omitted or
    /// incorrect disposition fails. Other graph queries still stop at calls.
    pub fn verify_paths<T: Clone + Eq, E>(
        code: &[Input<S>],
        entry: S::AnalysisPoint,
        admits: impl Fn(&S::Instruction, &S::AnalysisPoint) -> bool,
        initial: T,
        visit: impl Fn(PathStep<'_, S>, &mut T) -> Result<PathAction, E>,
    ) -> Result<(), PathError<S::SemanticError, E>> {
        Self::verify_paths_with_join(code, entry, admits, initial, |_, _| None, visit)
    }

    /// Verify an exception handler with exact joins and the direct-call
    /// summaries of [Self::verify_paths]. List all exits by original input
    /// index of the owner, once each. At least one must be an exception
    /// return. A wait must name its exact resume point outside the inventory.
    ///
    /// Check the frame when consumed, verify any wait continuation separately
    /// and acknowledge [PathAction::Exit] after any mandatory slot. Ordinary
    /// returns, indirect jumps and all undeclared boundaries are rejected.
    pub fn verify_handler_paths<T: Clone + Eq, E>(
        code: &[Input<S>],
        entry: S::AnalysisPoint,
        admits: impl Fn(&S::Instruction, &S::AnalysisPoint) -> bool,
        initial: T,
        exits: &[(usize, HandlerExit<S::AnalysisPoint>)],
        visit: impl Fn(PathStep<'_, S>, &mut T) -> Result<PathAction, E>,
    ) -> Result<(), PathError<S::SemanticError, E>> {
        Self::check_paths(
            code,
            entry,
            admits,
            initial,
            |_, _| None,
            Paths::Handler(exits),
            visit,
        )
    }

    /// Check a region from one entry to an exact, external continuation.
    /// Apply the direct-call and join rules of [Self::verify_paths_with_join].
    /// The only permitted exit is an ordinary, non-slot instruction falling
    /// through to `next` in the stated context. Acknowledge [PathAction::Exit]
    /// there. A branch, return, call slot or opaque exit cannot end the proof.
    ///
    /// Check any independent entries and the continuation separately. This
    /// does not establish that the enclosing routine returns or terminates.
    pub fn verify_fallthrough_paths<T: Clone + Eq, E>(
        code: &[Input<S>],
        entry: S::AnalysisPoint,
        admits: impl Fn(&S::Instruction, &S::AnalysisPoint) -> bool,
        initial: T,
        join: impl Fn(&T, &T) -> Option<T>,
        next: S::AnalysisPoint,
        visit: impl Fn(PathStep<'_, S>, &mut T) -> Result<PathAction, E>,
    ) -> Result<(), PathError<S::SemanticError, E>> {
        Self::check_paths(
            code,
            entry,
            admits,
            initial,
            join,
            Paths::Fallthrough(next),
            visit,
        )
    }

    /// As [Self::verify_paths], with a conservative join for unequal states.
    /// Return `None` to reject a conflict, or a state covering both inputs.
    /// Equal inputs are reused without calling `join`.
    ///
    /// Accepted joins must be associative, commutative and idempotent, with
    /// finite ascending chains. The verifier revisits a step whenever its
    /// incoming state changes. Transfers must be monotone and deterministic.
    /// Check every represented state and keep path history in `T`, not in
    /// external counters. All control edges and exit requirements still apply.
    pub fn verify_paths_with_join<T: Clone + Eq, E>(
        code: &[Input<S>],
        entry: S::AnalysisPoint,
        admits: impl Fn(&S::Instruction, &S::AnalysisPoint) -> bool,
        initial: T,
        join: impl Fn(&T, &T) -> Option<T>,
        visit: impl Fn(PathStep<'_, S>, &mut T) -> Result<PathAction, E>,
    ) -> Result<(), PathError<S::SemanticError, E>> {
        Self::verify_paths_with_calls(code, entry, admits, initial, join, &[], visit)
    }

    /// As [Self::verify_paths_with_join], admitting additional, explicitly
    /// resolved indirect calls. Supply one proposed destination per indirect
    /// linked owner, indexed in the original inventory. Each must be outside
    /// this routine. Direct calls need no entry. Missing targets stay opaque.
    ///
    /// **The map alone proves no target.** The policy must verify each
    /// destination using the incoming state at the owner on every visit,
    /// before a slot can overwrite the source. Confirm the call summary
    /// after any slot. Standalone semantics remain indirect throughout.
    pub fn verify_paths_with_calls<T: Clone + Eq, E>(
        code: &[Input<S>],
        entry: S::AnalysisPoint,
        admits: impl Fn(&S::Instruction, &S::AnalysisPoint) -> bool,
        initial: T,
        join: impl Fn(&T, &T) -> Option<T>,
        resolved: &[(usize, S::AnalysisPoint)],
        visit: impl Fn(PathStep<'_, S>, &mut T) -> Result<PathAction, E>,
    ) -> Result<(), PathError<S::SemanticError, E>> {
        let calls: Vec<_> = resolved
            .iter()
            .map(|(i, p)| (*i, IndirectCall::Target(p.clone())))
            .collect();
        Self::verify_paths_with_policy(
            code,
            entry,
            admits,
            initial,
            join,
            PathPolicy {
                indirect: &calls,
                refine: None,
            },
            visit,
        )
    }

    /// As [Self::verify_paths_with_calls], also permitting explicitly
    /// assumed external callbacks with no concrete destination. Each
    /// original input index may occur once. The policy must justify the
    /// target or interface on every arrival before the call slot and
    /// summarize the call after the slot. A return edge alone proves
    /// neither the interface nor the identity of a callee.
    ///
    /// When an edge refinement is supplied, join only at entries and
    /// multi-predecessor nodes. Elsewhere the latest transfer from the
    /// sole predecessor covers its earlier transfers without widening.
    pub fn verify_paths_with_policy<T: Clone + Eq, E>(
        code: &[Input<S>],
        entry: S::AnalysisPoint,
        admits: impl Fn(&S::Instruction, &S::AnalysisPoint) -> bool,
        initial: T,
        join: impl Fn(&T, &T) -> Option<T>,
        policy: PathPolicy<'_, S::AnalysisPoint, T>,
        visit: impl Fn(PathStep<'_, S>, &mut T) -> Result<PathAction, E>,
    ) -> Result<(), PathError<S::SemanticError, E>> {
        Self::verify_paths_with_routes(
            code,
            entry,
            admits,
            initial,
            join,
            PathRoutes {
                policy,
                local_jumps: &[],
            },
            visit,
        )
    }

    /// As [Self::verify_paths_with_policy], also following proposed local
    /// jumps. The visitor must establish the exact destination, including
    /// state, for each listed unconditional indirect jump before its slot.
    /// The target must be in this inventory. Its incoming state must agree
    /// with any slot effects. The owner and slot both continue normally.
    pub fn verify_paths_with_routes<T: Clone + Eq, E>(
        code: &[Input<S>],
        entry: S::AnalysisPoint,
        admits: impl Fn(&S::Instruction, &S::AnalysisPoint) -> bool,
        initial: T,
        join: impl Fn(&T, &T) -> Option<T>,
        routes: PathRoutes<'_, S::AnalysisPoint, T>,
        visit: impl Fn(PathStep<'_, S>, &mut T) -> Result<PathAction, E>,
    ) -> Result<(), PathError<S::SemanticError, E>> {
        Self::check_paths(
            code,
            entry,
            admits,
            initial,
            join,
            Paths::Routine(routes),
            visit,
        )
    }

    /// As [Self::verify_paths_with_join], selecting one exact profile at
    /// each propagated point. The selector must be deterministic, use only
    /// explicit point state and return an error for indeterminate widths.
    /// All profiles must have the same storage and control context rules.
    /// The selected profile checks both static semantics and encoding.
    /// Conflicting arrivals still fail. No instruction length is guessed.
    pub fn verify_paths_with_profiles<T: Clone + Eq, E>(
        code: &[Input<S>],
        entry: S::AnalysisPoint,
        select: impl Fn(&S::AnalysisPoint) -> Result<PathProfile<S>, S::SemanticError>,
        admits: impl Fn(&S::Instruction, &S::AnalysisPoint) -> bool,
        initial: T,
        join: impl Fn(&T, &T) -> Option<T>,
        visit: impl Fn(PathStep<'_, S>, &mut T) -> Result<PathAction, E>,
    ) -> Result<(), PathError<S::SemanticError, E>> {
        Self::check_paths(
            code,
            entry,
            admits,
            initial,
            join,
            Paths::Profiles(&select),
            visit,
        )
    }

    fn check_paths<T: Clone + Eq, E>(
        code: &[Input<S>],
        entry: S::AnalysisPoint,
        admits: impl Fn(&S::Instruction, &S::AnalysisPoint) -> bool,
        initial: T,
        join: impl Fn(&T, &T) -> Option<T>,
        paths: Paths<'_, S, T>,
        visit: impl Fn(PathStep<'_, S>, &mut T) -> Result<PathAction, E>,
    ) -> Result<(), PathError<S::SemanticError, E>> {
        let mut selector = None;
        let (policy, local_jumps, handler, continuation) = match paths {
            Paths::Profiles(select) => {
                selector = Some(select);
                (PathPolicy::default(), &[][..], None, None)
            }
            Paths::Routine(routes) => (routes.policy, routes.local_jumps, None, None),
            Paths::Handler(exits) => (PathPolicy::default(), &[][..], Some(exits), None),
            Paths::Fallthrough(end) => (PathPolicy::default(), &[][..], None, Some(end)),
        };
        let resolved = policy.indirect;
        let unencodable = std::cell::OnceCell::new();
        let graph = Self::build(
            code,
            entry,
            |op, at| match selector {
                Some(select) => {
                    let profile = select(at)?;
                    let pc = at.code_location();
                    if profile.encoded_len(op, &pc).is_none() {
                        unencodable.get_or_init(|| pc);
                    }
                    (profile.resolve)(op, at)
                }
                None => S::semantics(op, at),
            },
            Some(&admits),
            Calls::Check {
                linked: resolved,
                local: local_jumps,
            },
        );
        if let Some(pc) = unencodable.into_inner() {
            let i = code
                .iter()
                .position(|(location, _)| *location == pc)
                .expect("reached input");
            return Err(PathError::Encoding(i));
        }
        let graph = graph.map_err(|error| {
            // In a multi-profile routine the nominal profile cannot
            // diagnose the encoding at a different width.
            if selector.is_none()
                && let Some(index) = error.unencodable_input::<S>(code)
            {
                PathError::Encoding(index)
            } else {
                PathError::Flow(error)
            }
        })?;
        if graph.input.len() != code.len() {
            let mut seen = vec![false; code.len()];
            for &i in &graph.input {
                seen[i] = true;
            }
            return Err(PathError::Unreachable(
                seen.iter().position(|v| !*v).unwrap(),
            ));
        }

        for (index, (site, target)) in local_jumps.iter().enumerate() {
            let nodes = graph.facts.instructions();
            let Some(node) = graph.input.iter().position(|i| i == site) else {
                return Err(PathError::Unsupported(*site));
            };
            let flow = &nodes[node].semantics.control_flow;
            if local_jumps[..index].iter().any(|(prior, _)| prior == site)
                || flow.fallthrough.is_some()
                || !matches!(
                    flow.action,
                    ControlAction::Transfer {
                        target: ControlTarget::Indirect(_)
                    }
                )
                || !nodes.iter().any(|i| i.point == *target)
            {
                return Err(PathError::Unsupported(*site));
            }
        }

        for (index, &(site, _)) in resolved.iter().enumerate() {
            let Some(node) = graph.input.iter().position(|&i| i == site) else {
                return Err(PathError::Unsupported(site));
            };
            let flow = &graph.facts.instructions()[node].semantics.control_flow;
            if resolved[..index].iter().any(|(prior, _)| *prior == site)
                || flow.fallthrough.is_some()
                || !matches!(
                    flow.action,
                    ControlAction::LinkedTransfer {
                        target: ControlTarget::Indirect(_),
                        ..
                    }
                )
            {
                return Err(PathError::Unsupported(site));
            }
        }

        let approved = handler
            .map(|exits| graph.handler_exits(exits))
            .transpose()?;
        let mut incoming = vec![None; code.len()];
        incoming[0] = Some(initial);
        let mut work = VecDeque::from([0]);
        let mut queued = vec![false; code.len()];
        let mut reaches_exit = vec![false; code.len()];
        let mut exits = Vec::new();
        let mut next = Vec::new();
        while let Some(node) = work.pop_front() {
            queued[node] = false;
            let facts = &graph.facts.instructions()[node];
            let i = graph.input[node];
            let instruction = &code[i].1;
            if selector.is_none() {
                S::encode_one(instruction, &code[i].0).map_err(|_| PathError::Encoding(i))?;
            }
            let expected = if graph.exits[node].is_empty() {
                if continuation.is_some() && graph.opaque[node] {
                    return Err(PathError::Unsupported(i));
                }
                graph
                    .disposition(node, approved.as_deref())
                    .ok_or(PathError::Unsupported(i))?
            } else {
                let flow = &facts.semantics.control_flow;
                if continuation.is_none()
                    || graph.slot_owner(node).is_some()
                    || !matches!(flow.action, ControlAction::Continue)
                    || flow.delay_slot.is_some()
                    || flow.fallthrough != continuation
                {
                    return Err(PathError::Outside(i));
                }
                PathAction::Exit
            };
            next.clear();
            next.extend(graph.successors[node].iter().map(|&n| graph.input[n]));
            let step = PathStep {
                index: i,
                instruction,
                point: &facts.point,
                semantics: &facts.semantics,
                slot_owner: graph.slot_owner(node).map(|owner| graph.input[owner]),
                successors: &next,
            };
            let mut state = incoming[node].clone().expect("reachable input");
            let action = visit(step, &mut state).map_err(|error| PathError::Rejected(i, error))?;
            if action != expected {
                return Err(PathError::Action(i, expected));
            }
            if action == PathAction::Exit && !reaches_exit[node] {
                reaches_exit[node] = true;
                exits.push(node);
            }
            for &dst in &graph.successors[node] {
                let mut edge = state.clone();
                if let Some(refine) = policy.refine {
                    refine(i, graph.input[dst], &mut edge);
                }
                let merged = match &incoming[dst] {
                    None => edge,
                    Some(old) if *old == edge => continue,
                    Some(_)
                        if policy.refine.is_some()
                            && dst != 0
                            && graph.predecessors[dst].len() == 1 =>
                    {
                        edge
                    }
                    Some(old) => {
                        let merged =
                            join(old, &edge).ok_or(PathError::Conflict(graph.input[dst]))?;
                        if merged == *old {
                            continue;
                        }
                        merged
                    }
                };
                incoming[dst] = Some(merged);
                if !queued[dst] {
                    queued[dst] = true;
                    work.push_back(dst);
                }
            }
        }

        // A valid return on one arm cannot vouch for a closed loop on another.
        while let Some(node) = exits.pop() {
            for &pred in &graph.predecessors[node] {
                if !std::mem::replace(&mut reaches_exit[pred], true) {
                    exits.push(pred);
                }
            }
        }
        if let Some(node) = reaches_exit.iter().position(|v| !*v) {
            return Err(PathError::NoExit(graph.input[node]));
        }
        Ok(())
    }

    fn handler_exits<E>(
        &self,
        exits: &[(usize, HandlerExit<S::AnalysisPoint>)],
    ) -> Result<Vec<bool>, PathError<S::SemanticError, E>> {
        let nodes = self.facts.instructions();
        let mut approved = vec![false; nodes.len()];
        let mut has_return = false;
        for (site, exit) in exits {
            let Some(owner) = self.input.iter().position(|i| i == site) else {
                return Err(PathError::Unsupported(*site));
            };
            if approved[owner] || self.slot_owner(owner).is_some() {
                return Err(PathError::Unsupported(*site));
            }
            match (exit, &nodes[owner].semantics.control_flow.action) {
                (HandlerExit::ExceptionReturn, ControlAction::ExceptionReturn { .. }) => {
                    has_return = true;
                }
                (
                    HandlerExit::Wait { resume },
                    ControlAction::Boundary(ControlBoundary::Wait { resume: actual, .. }),
                ) if resume == actual
                    && !nodes
                        .iter()
                        .any(|n| n.point.code_location() == resume.code_location()) => {}
                _ => return Err(PathError::Unsupported(*site)),
            }
            approved[owner] = true;
        }
        if !has_return {
            return Err(PathError::NoExit(self.input[0]));
        }
        Ok(approved)
    }

    fn disposition(&self, node: usize, handler: Option<&[bool]>) -> Option<PathAction> {
        let owner = self.slot_owner(node).unwrap_or(node);
        let facts = &self.facts.instructions()[owner].semantics;
        let flow = &facts.control_flow;
        if self.opaque[node] {
            if flow.fallthrough.is_some()
                || S::invalidates_fallthrough_profile(&facts.location_accesses)
            {
                return None;
            }
            let approved = match handler {
                Some(exits) => exits[owner],
                None => matches!(
                    flow.action,
                    ControlAction::Return { .. }
                        | ControlAction::Transfer {
                            target: ControlTarget::Indirect(_)
                        }
                ),
            };
            return approved.then_some(PathAction::Exit);
        }
        if matches!(flow.action, ControlAction::LinkedTransfer { .. })
            && (owner != node || flow.delay_slot.is_none())
        {
            Some(PathAction::ResumeCall)
        } else {
            Some(PathAction::Continue)
        }
    }
}
