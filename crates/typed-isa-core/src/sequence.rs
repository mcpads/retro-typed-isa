//! Structural analysis of an ordered inventory of placed instructions.

use std::{collections::HashMap, error::Error, fmt, hash::Hash, ops::Range};

use crate::{
    ControlAction, ControlBoundary, ControlFlow, ControlTarget, DelaySlotExecution,
    DirectControlKind, InstructionSemantics, LocationAccess, StaticReference, StaticSemantics,
};

/// Project a point to its exact architectural location without losing address
/// space identity. Context is compared separately via equality of whole points.
pub trait LocatedPoint {
    /// The profile's architectural code location.
    type CodeLocation: Eq + Hash;
    /// The instruction address carried by this point.
    fn code_location(&self) -> Self::CodeLocation;
}

// Profiles with no extra context use the architectural PC as the entire point.
impl LocatedPoint for u16 {
    type CodeLocation = Self;
    fn code_location(&self) -> Self {
        *self
    }
}

impl LocatedPoint for u32 {
    type CodeLocation = Self;
    fn code_location(&self) -> Self {
        *self
    }
}

/// Failure to build the complete inventory. Indices refer to input order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SequenceError<E> {
    /// A typed instruction could not be analyzed at its supplied point.
    Semantics {
        /// The failed instruction.
        index: usize,
        /// The profile's original semantic error.
        source: E,
    },
    /// Two supplied instructions have the same architectural start, possibly
    /// with different contexts. Use separate inventories for alternate decodes.
    DuplicateLocation {
        /// The first instruction at this address.
        first: usize,
        /// The conflicting instruction.
        second: usize,
    },
}

impl<E: fmt::Display> fmt::Display for SequenceError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Semantics { index, source } => write!(f, "instruction {index}: {source}"),
            Self::DuplicateLocation { first, second } => {
                write!(f, "instructions {first} and {second} share a code location")
            }
        }
    }
}

impl<E: Error + 'static> Error for SequenceError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Semantics { source, .. } => Some(source),
            Self::DuplicateLocation { .. } => None,
        }
    }
}

/// Relationship between a destination and the supplied instruction starts.
/// This is a point lookup only. In particular, it does not compose delay slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    /// The complete point agrees with this input instruction.
    Internal(usize),
    /// This instruction has the same address but a different context.
    ContextMismatch(usize),
    /// A matching address exists but the source invalidates state needed
    /// to select its successor's decode profile.
    ProfileUnavailable(usize),
    /// No supplied instruction starts here. May include data or operand bytes.
    External,
}

/// Role of an explicit point in control-flow metadata. Return sites and
/// resumption points describe possible continuations, never guaranteed returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    /// An ordinary possible sequential successor.
    Fallthrough,
    /// A direct branch, jump or call.
    Direct(DirectControlKind),
    /// A slot that executes under the indicated condition.
    DelaySlot(DelaySlotExecution),
    /// A linked transfer's logical return site.
    ReturnSite,
    /// A direct trap handler or profile exit.
    BoundaryTarget,
    /// A trap or wait's architectural resumption point.
    Resume,
}

/// One source-indexed destination. See the source flow for predicates and slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequenceEdge<P> {
    /// Source instruction index in the input.
    pub source: usize,
    /// Role of the point in the instruction's control flow.
    pub kind: EdgeKind,
    /// The precise successor or continuation point supplied by the profile.
    pub target: P,
    /// Lookup result relative to the supplied inventory.
    pub destination: Destination,
}

/// One explicitly placed point with the semantics derived for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyzedInstruction<P, I, B, L, R> {
    /// Entry point with its supplied context.
    pub point: P,
    /// Complete static facts returned by the selected profile.
    pub semantics: InstructionSemantics<P, I, B, L, R>,
}

/// Static facts in input order, with structural block and destination indexes.
/// This is neither a reachability analysis nor a certificate of placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequenceAnalysis<P, I, B, L, R> {
    instructions: Vec<AnalyzedInstruction<P, I, B, L, R>>,
    blocks: Vec<Range<usize>>,
    edges: Vec<SequenceEdge<P>>,
}

/// Sequence result specialized to one exact profile.
pub type ProfileSequence<S> = SequenceAnalysis<
    <S as StaticSemantics>::AnalysisPoint,
    <S as StaticSemantics>::IndirectTarget,
    <S as StaticSemantics>::Boundary,
    <S as StaticSemantics>::Location,
    <S as StaticSemantics>::Reference,
>;

impl<P, I, B, L, R> SequenceAnalysis<P, I, B, L, R> {
    /// Analyze placed instructions with explicit profile selection per point.
    /// For a single exact profile use [StaticSemantics::analyze_sequence].
    /// The supplied function must return the architectural facts for that point.
    /// Only mix profiles when the point represents all varying decode state.
    /// Keep implicit profile inputs such as the i386 D bit fixed per inventory.
    /// `is_entry` marks additional block starts, such as public routine entries.
    /// Supply [StaticSemantics::invalidates_fallthrough_profile] for the selected
    /// architecture when decode state can be lost outside the point.
    pub fn try_analyze<T, E>(
        input: impl IntoIterator<Item = (P, T)>,
        mut semantics: impl FnMut(T, &P) -> Result<InstructionSemantics<P, I, B, L, R>, E>,
        is_entry: impl Fn(&P) -> bool,
        invalidates_profile: impl Fn(&[LocationAccess<L>]) -> bool,
    ) -> Result<Self, SequenceError<E>>
    where
        P: LocatedPoint + Clone + Eq,
    {
        let mut starts = HashMap::new();
        let mut instructions = Vec::new();
        for (index, (point, instruction)) in input.into_iter().enumerate() {
            if let Some(first) = starts.insert(point.code_location(), index) {
                return Err(SequenceError::DuplicateLocation {
                    first,
                    second: index,
                });
            }
            let facts = semantics(instruction, &point)
                .map_err(|source| SequenceError::Semantics { index, source })?;
            instructions.push(AnalyzedInstruction {
                point,
                semantics: facts,
            });
        }

        // Join only an adjacent ordinary continuation with equal context.
        // Mark incoming targets separately so a backward jump can split a run.
        let mut leaders = vec![false; instructions.len() + 1];
        leaders[0] = true;
        leaders[instructions.len()] = true;
        let mut edges = Vec::new();
        for (source, item) in instructions.iter().enumerate() {
            let flow = &item.semantics.control_flow;
            let ordinary =
                matches!(flow.action, ControlAction::Continue) && flow.delay_slot.is_none();
            let lost_profile = ordinary && invalidates_profile(&item.semantics.location_accesses);
            if is_entry(&item.point) {
                leaders[source] = true;
            }
            if !ordinary
                || lost_profile
                || flow.fallthrough.as_ref() != instructions.get(source + 1).map(|item| &item.point)
            {
                leaders[source + 1] = true;
            }
            for_each_point(flow, |kind, target| {
                let destination = match starts.get(&target.code_location()) {
                    None => Destination::External,
                    Some(&index) => {
                        if !ordinary || kind != EdgeKind::Fallthrough || index != source + 1 {
                            leaders[index] = true;
                        }
                        if matches!(kind, EdgeKind::DelaySlot(_)) {
                            // A slot's standalone fallthrough cannot be composed
                            // into the enclosing transfer without profile rules.
                            leaders[index + 1] = true;
                        }
                        if lost_profile && kind == EdgeKind::Fallthrough {
                            Destination::ProfileUnavailable(index)
                        } else if instructions[index].point == *target {
                            Destination::Internal(index)
                        } else {
                            Destination::ContextMismatch(index)
                        }
                    }
                };
                edges.push(SequenceEdge {
                    source,
                    kind,
                    target: target.clone(),
                    destination,
                });
            });
        }
        let mut blocks = Vec::new();
        let mut start = 0;
        for (end, leader) in leaders.into_iter().enumerate().skip(1) {
            if leader {
                blocks.push(start..end);
                start = end;
            }
        }
        Ok(Self {
            instructions,
            blocks,
            edges,
        })
    }

    /// Each explicit input point paired with its complete static facts.
    pub fn instructions(&self) -> &[AnalyzedInstruction<P, I, B, L, R>] {
        &self.instructions
    }

    /// Half-open instruction index ranges. Each range starts at a block entry.
    pub fn basic_blocks(&self) -> &[Range<usize>] {
        &self.blocks
    }

    /// All named control points, including conditional and delayed continuations.
    pub fn edges(&self) -> &[SequenceEdge<P>] {
        &self.edges
    }

    /// Direct branches, jumps and calls only, in input order.
    pub fn direct_transfers(&self) -> impl Iterator<Item = &SequenceEdge<P>> {
        self.edges
            .iter()
            .filter(|edge| matches!(edge.kind, EdgeKind::Direct(_)))
    }

    /// Non-sequential actions, including indirect transfers, returns and traps
    /// which may have no named destination in [Self::edges].
    pub fn control_boundaries(&self) -> impl Iterator<Item = (usize, &ControlFlow<P, I, B>)> {
        self.instructions
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                let flow = &item.semantics.control_flow;
                (!matches!(flow.action, ControlAction::Continue)).then_some((index, flow))
            })
    }

    /// Every access with source index, direction and occurrence, without deduplication.
    pub fn location_accesses(&self) -> impl Iterator<Item = (usize, &LocationAccess<L>)> {
        self.instructions
            .iter()
            .enumerate()
            .flat_map(|(index, item)| {
                item.semantics
                    .location_accesses
                    .iter()
                    .map(move |a| (index, a))
            })
    }

    /// Every non-control static reference with its source index.
    pub fn static_references(&self) -> impl Iterator<Item = (usize, &StaticReference<R>)> {
        self.instructions
            .iter()
            .enumerate()
            .flat_map(|(index, item)| {
                item.semantics
                    .static_references
                    .iter()
                    .map(move |r| (index, r))
            })
    }

    /// Could any instruction in the inventory read overlapping storage?
    /// A symbolic address is relative to each instruction's own entry.
    /// This query does not propagate register updates between instructions.
    pub fn may_read<S: StaticSemantics<Location = L>>(&self, location: &L) -> bool {
        self.instructions
            .iter()
            .any(|item| item.semantics.may_read::<S>(location))
    }

    /// Could any instruction in the inventory write overlapping storage?
    /// A symbolic address is relative to each instruction's own entry.
    /// This query does not propagate register updates between instructions.
    pub fn may_write<S: StaticSemantics<Location = L>>(&self, location: &L) -> bool {
        self.instructions
            .iter()
            .any(|item| item.semantics.may_write::<S>(location))
    }
}

fn for_each_point<'a, P, I, B>(
    flow: &'a ControlFlow<P, I, B>,
    mut visit: impl FnMut(EdgeKind, &'a P),
) {
    if let Some(slot) = &flow.delay_slot {
        visit(EdgeKind::DelaySlot(slot.execution), &slot.point);
    }
    if let Some((target, kind)) = flow.action.direct_transfer() {
        visit(EdgeKind::Direct(kind), target);
    }
    match &flow.action {
        ControlAction::LinkedTransfer { return_site, .. } => {
            visit(EdgeKind::ReturnSite, return_site)
        }
        ControlAction::Boundary(boundary) => {
            match boundary {
                ControlBoundary::Trap {
                    target: Some(ControlTarget::Direct(point)),
                    ..
                }
                | ControlBoundary::ProfileExit {
                    target: Some(ControlTarget::Direct(point)),
                    ..
                } => visit(EdgeKind::BoundaryTarget, point),
                _ => {}
            }
            match boundary {
                ControlBoundary::Trap {
                    resume: Some(point),
                    ..
                }
                | ControlBoundary::Wait { resume: point, .. } => visit(EdgeKind::Resume, point),
                _ => {}
            }
        }
        _ => {}
    }
    if let Some(point) = &flow.fallthrough {
        visit(EdgeKind::Fallthrough, point);
    }
}
