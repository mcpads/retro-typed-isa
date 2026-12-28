//! Propagate explicit entry contexts and compute conservative register liveness.

use crate::{
    AccessKind, AccessOccurrence, ControlAction, ControlTarget, DelaySlotExecution, LocatedPoint,
    ProfileSequence, SequenceError, StaticSemantics, StorageRelation, TypedIsa,
};
use std::collections::{HashMap, VecDeque};

mod paths;
pub use paths::{
    HandlerExit, IndirectCall, PathAction, PathError, PathPolicy, PathProfile, PathRoutes, PathStep,
};

// A graph with assumed returns is private to the invariant check. It cannot
// be used for liveness or reaching definitions across unmodeled callees.
#[derive(Clone, Copy)]
enum Calls<'a, P> {
    Opaque,
    Check {
        linked: &'a [(usize, IndirectCall<P>)],
        local: &'a [(usize, P)],
    },
}

/// A reachable graph in discovery order. Each instruction starts at one
/// unambiguous point. Edges through unmodeled execution end at opaque exits.
#[derive(Debug)]
pub struct FlowGraph<S: StaticSemantics> {
    facts: ProfileSequence<S>,
    input: Vec<usize>,
    predecessors: Vec<Vec<usize>>,
    successors: Vec<Vec<usize>>,
    slot_owners: Vec<Option<usize>>,
    opaque: Vec<bool>,
    exits: Vec<Vec<S::AnalysisPoint>>,
}

/// Inconsistent inventory or unavailable facts during propagation.
#[derive(Debug)]
pub enum FlowError<E> {
    /// Missing initial instruction.
    MissingEntry,
    /// Two instructions at the same architectural address.
    DuplicateLocation,
    /// Different states reached one instruction in the input slice.
    ConflictingEntry(usize),
    /// A reachable delayed transfer has no supplied slot at its required point.
    MissingSlot(usize),
    /// Unsupported slot execution condition, slot instruction or independent entry.
    UnsafeSlot(usize),
    /// The selected profile rejected an instruction at its derived point.
    Semantics(SequenceError<E>),
}

impl<E: std::fmt::Display> std::fmt::Display for FlowError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingEntry => write!(f, "missing graph entry"),
            Self::DuplicateLocation => write!(f, "duplicate graph address"),
            Self::ConflictingEntry(i) => write!(f, "conflicting contexts at input instruction {i}"),
            Self::MissingSlot(i) => write!(f, "missing slot after input instruction {i}"),
            Self::UnsafeSlot(i) => write!(f, "unsafe slot or arrival at input instruction {i}"),
            Self::Semantics(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for FlowError<E> {}

impl<E> FlowError<E> {
    /// If a reachable instruction failed semantic analysis, check its
    /// encoding independently at the original input location. Supply
    /// the same inventory used to build the graph, in its original order.
    ///
    /// Profiles may validate operands while deriving their facts. This
    /// lets callers distinguish an encoding failure from missing context
    /// without visiting unrelated or unreachable instructions.
    pub fn unencodable_input<S: StaticSemantics<SemanticError = E>>(
        &self,
        code: &[(S::CodeLocation, S::Instruction)],
    ) -> Option<usize> {
        let Self::Semantics(SequenceError::Semantics { index, .. }) = self else {
            return None;
        };
        let (pc, instruction) = code.get(*index)?;
        S::encode_one(instruction, pc).is_err().then_some(*index)
    }
}

type SlotPolicy<'a, S> =
    dyn Fn(&<S as TypedIsa>::Instruction, &<S as StaticSemantics>::AnalysisPoint) -> bool + 'a;
type Input<S> = (<S as TypedIsa>::CodeLocation, <S as TypedIsa>::Instruction);

impl<S: StaticSemantics> FlowGraph<S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: std::hash::Hash,
{
    /// Follow ordinary continuations and direct non-linking transfers from
    /// one entry. Stop at calls, indirect transfers, boundaries, lost profile
    /// state and delayed execution. Unreachable inputs have no graph index.
    pub fn propagate(
        code: &[Input<S>],
        entry: S::AnalysisPoint,
    ) -> Result<Self, FlowError<S::SemanticError>> {
        Self::propagate_with(code, entry, S::semantics)
    }

    /// As in [Self::propagate], selecting exact semantics per point when all
    /// varying decode state is encoded in that point. The function must be
    /// deterministic and use the same storage and profile invalidation rules.
    pub fn propagate_with(
        code: &[Input<S>],
        entry: S::AnalysisPoint,
        semantics: impl Fn(&S::Instruction, &S::AnalysisPoint) -> crate::ProfileSemanticsResult<S>,
    ) -> Result<Self, FlowError<S::SemanticError>> {
        Self::build(code, entry, semantics, None, Calls::Opaque)
    }

    /// Follow each delay slot on the paths where it executes. Supply an
    /// policy that admits the slot at this placement. The profile then
    /// checks or refines its facts with [StaticSemantics::refine_delay_slot].
    /// The caller must cover any remaining context. The slot must be an
    /// ordinary instruction with a known context, with no independent arrival
    /// on any reached path. An annulled arm of a direct branch bypasses
    /// the slot. A call ends at its executed slot with an opaque exit.
    /// Missing slots and ambiguous conditional destinations fail.
    pub fn propagate_with_slots(
        code: &[Input<S>],
        entry: S::AnalysisPoint,
        admits: impl Fn(&S::Instruction, &S::AnalysisPoint) -> bool,
    ) -> Result<Self, FlowError<S::SemanticError>> {
        Self::build(code, entry, S::semantics, Some(&admits), Calls::Opaque)
    }

    fn build(
        code: &[Input<S>],
        entry: S::AnalysisPoint,
        semantics: impl Fn(&S::Instruction, &S::AnalysisPoint) -> crate::ProfileSemanticsResult<S>,
        admits: Option<&SlotPolicy<'_, S>>,
        calls: Calls<'_, S::AnalysisPoint>,
    ) -> Result<Self, FlowError<S::SemanticError>> {
        let mut indices = HashMap::new();
        for (i, (address, _)) in code.iter().enumerate() {
            if indices.insert(address.clone(), i).is_some() {
                return Err(FlowError::DuplicateLocation);
            }
        }
        let start = *indices
            .get(&entry.code_location())
            .ok_or(FlowError::MissingEntry)?;
        // A slot inherits its owner's post-slot destinations. Keep that context
        // distinct from execution at the same PC as an ordinary instruction.
        let mut queue = VecDeque::from([(start, entry, None)]);
        let mut seen = HashMap::new();
        let mut reached = Vec::new();
        let mut preds = vec![Vec::new(); code.len()];
        let mut opaque = Vec::new();
        let mut exits = Vec::new();
        let mut input: Vec<usize> = Vec::new();
        let mut slot_owners = Vec::new();
        while let Some((i, point, incoming)) = queue.pop_front() {
            let owner: Option<usize> = incoming.as_ref().map(|(index, _, _)| *index);
            if let Some((previous, old_owner)) = seen.get(&i) {
                if previous != &point {
                    return Err(FlowError::ConflictingEntry(i));
                }
                if *old_owner != owner {
                    return Err(FlowError::UnsafeSlot(i));
                }
                continue;
            }
            seen.insert(i, (point.clone(), owner));
            let mut facts = semantics(&code[i].1, &point).map_err(|source| {
                FlowError::Semantics(SequenceError::Semantics { index: i, source })
            })?;
            if let Some(transfer) = owner {
                if !admits.is_some_and(|allows| allows(&code[i].1, &point)) {
                    return Err(FlowError::UnsafeSlot(i));
                }
                // Owners are in discovery order, code is in input order.
                S::refine_delay_slot(&code[input[transfer]].1, &code[i].1, &point, &mut facts)
                    .map_err(|source| {
                        FlowError::Semantics(SequenceError::Semantics { index: i, source })
                    })?;
            }
            let flow = &facts.control_flow;
            let lost = S::invalidates_fallthrough_profile(&facts.location_accesses);
            let ordinary =
                matches!(flow.action, ControlAction::Continue) && flow.fallthrough.is_some();
            let mut blocked = lost
                || !(ordinary
                    || matches!(
                        flow.action,
                        ControlAction::Transfer {
                            target: ControlTarget::Direct(_)
                        }
                    ));
            let mut next: Vec<_> = flow
                .fallthrough
                .iter()
                .chain(flow.action.direct_transfer().map(|(p, _)| p))
                .cloned()
                .collect();
            if let Calls::Check { local, .. } = calls
                && !lost
                && flow.fallthrough.is_none()
                && matches!(
                    flow.action,
                    ControlAction::Transfer {
                        target: ControlTarget::Indirect(_)
                    }
                )
                && let Some((_, target)) = local.iter().find(|(site, _)| *site == i)
            {
                blocked = false;
                next.push(target.clone());
            }
            if let Calls::Check {
                linked: resolved, ..
            } = calls
                && !lost
                && flow.fallthrough.is_none()
                && let ControlAction::LinkedTransfer {
                    target,
                    return_site,
                } = &flow.action
                && match target {
                    ControlTarget::Direct(p) => !indices.contains_key(&p.code_location()),
                    ControlTarget::Indirect(_) => resolved.iter().any(|(site, call)| {
                        *site == i
                            && match call {
                                IndirectCall::Target(p) => {
                                    !indices.contains_key(&p.code_location())
                                }
                                IndirectCall::External => true,
                            }
                    }),
                }
            {
                // Admission still requires an explicit summary at the call
                // boundary (after any slot) and a local return site.
                blocked = false;
                next.clear();
                next.push(return_site.clone());
            }
            let id = reached.len();
            if let Some((_, stop, destinations)) = incoming {
                if lost || !ordinary || flow.delay_slot.is_some() {
                    return Err(FlowError::UnsafeSlot(i));
                }
                blocked = stop;
                next = destinations;
                let after = flow.fallthrough.as_ref().expect("ordinary slot");
                for dest in &mut next {
                    *dest = S::after_delay_slot(dest.clone(), after);
                }
            } else if let Some(slot) = &flow.delay_slot {
                if admits.is_some() {
                    if lost {
                        return Err(FlowError::UnsafeSlot(i));
                    }
                    // Split by *outcome*, even when both addresses coincide.
                    // Only the executed arm inherits slot effects and context.
                    // A conditional link is opaque on the calling arm alone.
                    let destinations = match slot.execution {
                        DelaySlotExecution::Always => std::mem::take(&mut next),
                        condition => {
                            let (Some(fall), Some((taken, _))) =
                                (&flow.fallthrough, flow.action.direct_transfer())
                            else {
                                return Err(FlowError::UnsafeSlot(i));
                            };
                            let (through, bypass) = match condition {
                                DelaySlotExecution::WhenTransferOccurs => (taken, fall),
                                DelaySlotExecution::WhenFallthroughOccurs if !blocked => {
                                    (fall, taken)
                                }
                                _ => return Err(FlowError::UnsafeSlot(i)),
                            };
                            next.clear();
                            next.push(bypass.clone());
                            vec![through.clone()]
                        }
                    };
                    let target = *indices
                        .get(&slot.point.code_location())
                        .ok_or(FlowError::MissingSlot(i))?;
                    preds[target].push(id);
                    queue.push_back((
                        target,
                        slot.point.clone(),
                        Some((id, blocked, destinations)),
                    ));
                    blocked = false;
                } else {
                    blocked = true
                }
            }
            let mut outside = Vec::new();
            if !blocked {
                for dest in next {
                    if let Some(&target) = indices.get(&dest.code_location()) {
                        if preds[target].last() != Some(&id) {
                            preds[target].push(id);
                        }
                        queue.push_back((target, dest, None));
                    } else if !outside.contains(&dest) {
                        outside.push(dest);
                    }
                }
            }
            opaque.push(blocked);
            exits.push(outside);
            input.push(i);
            slot_owners.push(owner);
            reached.push((point, facts));
        }
        let mut successors = vec![Vec::new(); reached.len()];
        let mut predecessors = Vec::with_capacity(reached.len());
        for (id, &i) in input.iter().enumerate() {
            for &p in &preds[i] {
                successors[p].push(id)
            }
            predecessors.push(std::mem::take(&mut preds[i]));
        }
        let facts = crate::SequenceAnalysis::try_analyze(
            reached,
            |f, _| Ok(f),
            |_| false,
            S::invalidates_fallthrough_profile,
        )
        .map_err(FlowError::Semantics)?;
        Ok(Self {
            facts,
            predecessors,
            input,
            successors,
            slot_owners,
            opaque,
            exits,
        })
    }

    /// Underlying point and edge inventory, with entry at index zero.
    /// Named destinations on opaque instructions remain descriptive only.
    pub fn facts(&self) -> &ProfileSequence<S> {
        &self.facts
    }

    /// Original input position for a discovery index.
    pub fn input_index(&self, index: usize) -> Option<usize> {
        self.input.get(index).copied()
    }

    /// The delayed transfer governing this slot, if any, in discovery order.
    pub fn slot_owner(&self, index: usize) -> Option<usize> {
        self.slot_owners.get(index).copied().flatten()
    }

    /// Actual reachable successors within this graph. With composition enabled
    /// an executing arm leads to its slot, then its destinations. An
    /// annulled arm leads directly to its destination from the owner.
    pub fn successors(&self, index: usize) -> Option<&[usize]> {
        self.successors.get(index).map(Vec::as_slice)
    }

    /// Known destinations outside the supplied inventory by discovery index.
    pub fn external_successors(&self, index: usize) -> Option<&[S::AnalysisPoint]> {
        self.exits.get(index).map(Vec::as_slice)
    }

    /// Graph predecessors by discovery index. None for an invalid index.
    pub fn predecessors(&self, index: usize) -> Option<&[usize]> {
        self.predecessors.get(index).map(Vec::as_slice)
    }

    /// Instructions whose continuation cannot be propagated.
    pub fn opaque_exits(&self) -> impl Iterator<Item = usize> + '_ {
        self.opaque
            .iter()
            .enumerate()
            .filter_map(|(i, b)| b.then_some(i))
    }

    /// Compute live-in bits for one architectural register or flag. An opaque
    /// exit keeps it live. The caller supplies liveness at known external
    /// points, returning true whenever uncertain. Only use on code with immediate
    /// architectural writes. Exclude pending results and load delays. Do not
    /// query symbolic memory.
    pub fn live_in(
        &self,
        location: &S::Location,
        external: impl Fn(&S::AnalysisPoint) -> bool,
    ) -> Vec<bool> {
        let mut live = vec![false; self.opaque.len()];
        let mut kill = vec![false; live.len()];
        let mut work = Vec::new();
        for (i, item) in self.facts.instructions().iter().enumerate() {
            let facts = &item.semantics;
            kill[i] = facts.location_accesses.iter().any(|a| {
                a.kind == AccessKind::Write
                    && a.occurrence == AccessOccurrence::Always
                    && S::storage_relation(&a.location, location) == StorageRelation::Same
            });
            if self.opaque[i]
                || facts.may_read::<S>(location)
                || (!kill[i] && self.exits[i].iter().any(&external))
            {
                live[i] = true;
                work.push(i);
            }
        }
        while let Some(i) = work.pop() {
            for &p in &self.predecessors[i] {
                if !live[p] && !kill[p] {
                    live[p] = true;
                    work.push(p);
                }
            }
        }
        live
    }
}
