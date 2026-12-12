//! Propagate explicit entry contexts and compute conservative register liveness.

use crate::{
    AccessKind, AccessOccurrence, ControlAction, ControlTarget, LocatedPoint, ProfileSequence,
    SequenceError, StaticSemantics, StorageRelation, TypedIsa,
};
use std::collections::{HashMap, VecDeque};

/// A reachable graph in discovery order. Each instruction starts at one
/// unambiguous point. Edges through unmodeled execution end at opaque exits.
#[derive(Debug)]
pub struct FlowGraph<S: StaticSemantics> {
    facts: ProfileSequence<S>,
    predecessors: Vec<Vec<usize>>,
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
    /// The selected profile rejected an instruction at its derived point.
    Semantics(SequenceError<E>),
}

impl<E: std::fmt::Display> std::fmt::Display for FlowError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingEntry => write!(f, "missing graph entry"),
            Self::DuplicateLocation => write!(f, "duplicate graph address"),
            Self::ConflictingEntry(i) => write!(f, "conflicting contexts at input instruction {i}"),
            Self::Semantics(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for FlowError<E> {}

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
        let mut indices = HashMap::new();
        for (i, (address, _)) in code.iter().enumerate() {
            if indices.insert(address.clone(), i).is_some() {
                return Err(FlowError::DuplicateLocation);
            }
        }
        let start = *indices
            .get(&entry.code_location())
            .ok_or(FlowError::MissingEntry)?;
        let mut queue = VecDeque::from([(start, entry)]);
        let mut seen = HashMap::new();
        let mut reached = Vec::new();
        let mut preds = vec![Vec::new(); code.len()];
        let mut opaque = Vec::new();
        let mut exits = Vec::new();
        while let Some((i, point)) = queue.pop_front() {
            if let Some(previous) = seen.get(&i) {
                if previous != &point {
                    return Err(FlowError::ConflictingEntry(i));
                }
                continue;
            }
            seen.insert(i, point.clone());
            let facts = semantics(&code[i].1, &point).map_err(|source| {
                FlowError::Semantics(SequenceError::Semantics { index: i, source })
            })?;
            let flow = &facts.control_flow;
            let blocked = flow.delay_slot.is_some()
                || (matches!(flow.action, ControlAction::Continue) && flow.fallthrough.is_none())
                || S::invalidates_fallthrough_profile(&facts.location_accesses)
                || !matches!(
                    flow.action,
                    ControlAction::Continue
                        | ControlAction::Transfer {
                            target: ControlTarget::Direct(_)
                        }
                );
            let mut outside = Vec::new();
            if !blocked {
                let direct = flow.action.direct_transfer().map(|(point, _)| point);
                for next in flow.fallthrough.iter().chain(direct) {
                    if let Some(&target) = indices.get(&next.code_location()) {
                        if preds[target].last() != Some(&reached.len()) {
                            preds[target].push(reached.len());
                        }
                        queue.push_back((target, next.clone()));
                    } else {
                        outside.push(next.clone());
                    }
                }
            }
            opaque.push(blocked);
            exits.push(outside);
            reached.push((i, point, facts));
        }
        let predecessors = reached
            .iter()
            .map(|(i, ..)| std::mem::take(&mut preds[*i]))
            .collect();
        let facts = crate::SequenceAnalysis::try_analyze(
            reached.into_iter().map(|(_, p, f)| (p, f)),
            |f, _| Ok(f),
            |_| false,
            S::invalidates_fallthrough_profile,
        )
        .map_err(FlowError::Semantics)?;
        Ok(Self {
            facts,
            predecessors,
            opaque,
            exits,
        })
    }

    /// Underlying point and edge inventory, with entry at index zero.
    /// Named destinations on opaque instructions remain descriptive only.
    pub fn facts(&self) -> &ProfileSequence<S> {
        &self.facts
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
