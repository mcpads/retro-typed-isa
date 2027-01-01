//! First destinations of value decisions on an already checked SuperH graph.

mod pair;
use pair::Pair;
pub use pair::{ComparisonLoad, ComparisonRoutes};

use super::{FieldUpdate, Frame, Function, Machine, fields};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::RangeInclusive,
};
use typed_isa_core::{AccessKind, ControlAction, ControlTarget, LocatedPoint, PathStep};

/// Which word is partitioned. Both variants name the load instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldInput {
    /// The original word from a [super::FieldRead].
    Loaded(u32),
    /// The word written by a [FieldUpdate] of that read.
    Updated(u32),
}

/// A total mapping from raw words to first destination PCs. Conditional on
/// reaching the declared load. The destinations are stops, not code to run.
///
/// Supports SH-2 and SH-4 forward decisions with BT, BF and BRA/NOP.
/// EQ immediates are sign-extended. GE, GT, PL and PZ are signed. HS and
/// HI are unsigned. Register thresholds must be proved constants.
#[derive(Debug, Clone, Copy)]
pub struct FieldRoutes<'a> {
    /// Unique input load in this body's route declarations.
    pub input: FieldInput,
    /// Nonempty, pairwise disjoint inclusive ranges with their destinations.
    pub cases: &'a [(RangeInclusive<u32>, u32)],
    /// First destination for every remaining word (at least one).
    pub otherwise: u32,
}

/// An unsupported decision or one concrete counterexample.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RouteError {
    /// Invalid declaration, operation or edge.
    #[error("SuperH route at {0:#010x}: {1}")]
    Invalid(u32, &'static str),
    /// Load PC, tested word, expected first PC, actual first PC.
    #[error("field route at {0:#010x}: input {1:#010x} expected {2:#010x}, reached {3:#010x}")]
    Mismatch(u32, u32, u32, u32),
    /// Load PCs, a counterexample in left/right order and both destinations.
    #[error(
        "comparison at {left_load:#010x} and {right_load:#010x}: inputs {left:#010x} and {right:#010x} expected {expected:#010x}, reached {actual:#010x}"
    )]
    PairMismatch {
        /// Load instruction for the left operand.
        left_load: u32,
        /// Load instruction for the right operand.
        right_load: u32,
        /// Left register value after extension.
        left: u32,
        /// Right register value after extension.
        right: u32,
        /// First destination required by the ordering.
        expected: u32,
        /// First destination selected by the instructions.
        actual: u32,
    },
}

use RouteError::Invalid;

#[cfg_attr(
    not(any(feature = "sh2-core", feature = "sh4-core")),
    expect(
        dead_code,
        reason = "only SuperH supplies relations to the shared route checker"
    )
)]
#[derive(Clone, Copy)]
pub(crate) enum Relation {
    Eq,
    Ge,
    Gt,
    Hs,
    Hi,
}

#[cfg_attr(
    not(any(feature = "sh2-core", feature = "sh4-core")),
    expect(dead_code, reason = "the PSX route decoder always yields Other")
)]
pub(crate) enum Op<L> {
    Load(u8, L),
    Immediate(Relation, L, u32),
    Pair(Relation, L, L),
    Branch(bool),
    Bra,
    Nop,
    Other,
}

#[cfg(any(feature = "sh2-core", feature = "sh4-core"))]
macro_rules! superh {
    ($isa:ident, $reg:path) => {
        fn route_op(i: &Self::Instruction) -> super::routes::Op<Self::Location> {
            use super::routes::{Op, Relation::*};
            use $isa::Instruction::*;
            match *i {
                MovWLoad { rn, .. } | MovWR0LoadIndexed { rn, .. } => Op::Load(2, $reg(rn)),
                MovWDispLoad { .. } => Op::Load(2, $reg($isa::Register::R0)),
                MovLLoad { rn, .. } | MovLR0LoadIndexed { rn, .. } | MovLDispLoad { rn, .. } => {
                    Op::Load(4, $reg(rn))
                }
                CmpEqImm { imm } => {
                    Op::Immediate(Eq, $reg($isa::Register::R0), i32::from(imm) as u32)
                }
                CmpPl { rn } => Op::Immediate(Gt, $reg(rn), 0),
                CmpPz { rn } => Op::Immediate(Ge, $reg(rn), 0),
                CmpEq { rm, rn } => Op::Pair(Eq, $reg(rn), $reg(rm)),
                CmpGe { rm, rn } => Op::Pair(Ge, $reg(rn), $reg(rm)),
                CmpGt { rm, rn } => Op::Pair(Gt, $reg(rn), $reg(rm)),
                CmpHs { rm, rn } => Op::Pair(Hs, $reg(rn), $reg(rm)),
                CmpHi { rm, rn } => Op::Pair(Hi, $reg(rn), $reg(rm)),
                Bt { .. } => Op::Branch(true),
                Bf { .. } => Op::Branch(false),
                Bra { .. } => Op::Bra,
                Nop => Op::Nop,
                _ => Op::Other,
            }
        }
    };
}
#[cfg(any(feature = "sh2-core", feature = "sh4-core"))]
pub(super) use superh;

#[derive(Clone, Copy)]
struct Test {
    relation: Relation,
    // None means the other loaded word in a two-input decision.
    limit: Option<u32>,
    reversed: bool,
}

impl Test {
    fn holds(self, word: u32, other: u32) -> bool {
        let limit = self.limit.unwrap_or(other);
        let (a, b) = if self.reversed {
            (limit, word)
        } else {
            (word, limit)
        };
        match self.relation {
            Relation::Eq => a == b,
            Relation::Ge => (a as i32) >= (b as i32),
            Relation::Gt => (a as i32) > (b as i32),
            Relation::Hs => a >= b,
            Relation::Hi => a > b,
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Next,
    Compare(Test),
    Branch { on_set: bool, taken: u32, fall: u32 },
    Unsupported,
}

struct Node {
    action: Action,
    slot: bool,
    next: Vec<u32>,
}

#[derive(Clone, Copy)]
enum Decision<'a, L> {
    Field {
        claim: FieldRoutes<'a>,
        source: L,
        update: Option<FieldUpdate>,
    },
    Pair(Pair<L>),
}

pub(super) struct Check<'a, L> {
    decision: Decision<'a, L>,
    load: u32,
    nodes: BTreeMap<u32, Node>,
}

pub(super) fn checks<'a, S: Machine>(
    f: &Function<'a, S::Instruction, S::Location>,
) -> Result<Vec<Check<'a, S::Location>>, RouteError> {
    let mut seen = BTreeSet::new();
    let mut checks = Vec::new();
    for &claim in f.claims.routes {
        let load = match claim.input {
            FieldInput::Loaded(pc) | FieldInput::Updated(pc) => pc,
        };
        if S::TEST_FLAG.is_none() || !seen.insert(load) {
            return Err(Invalid(load, "expected a unique SuperH load"));
        }
        let read = f
            .reads
            .iter()
            .find(|r| r.site == load)
            .ok_or(Invalid(load, "undeclared field read"))?;
        let update = match claim.input {
            FieldInput::Loaded(_) => None,
            FieldInput::Updated(_) => Some(
                *f.claims
                    .updates
                    .iter()
                    .find(|u| u.load == load)
                    .ok_or(Invalid(load, "undeclared field update"))?,
            ),
        };
        let mut count = 0u64;
        for (i, (range, _)) in claim.cases.iter().enumerate() {
            if range.is_empty()
                || claim.cases[..i]
                    .iter()
                    .any(|(r, _)| r.start() <= range.end() && range.start() <= r.end())
            {
                return Err(Invalid(load, "empty or overlapping ranges"));
            }
            count += u64::from(range.end() - range.start()) + 1;
        }
        if count == 0 || count > u64::from(u32::MAX) {
            return Err(Invalid(load, "need both cases and a remainder"));
        }
        checks.push(Check {
            decision: Decision::Field {
                claim,
                source: read.destination,
                update,
            },
            load,
            nodes: BTreeMap::new(),
        });
    }
    for &claim in f.claims.comparisons {
        let pair = Pair::new::<S>(claim, f.code.unwrap_or_default())?;
        checks.push(Check {
            load: pair.first(),
            decision: Decision::Pair(pair),
            nodes: BTreeMap::new(),
        });
    }
    Ok(checks)
}

impl<L: Copy + Eq> Check<'_, L> {
    // Keep the latest input to each instruction, including any weakened
    // constants after a join. These facts never refine the call graph.
    pub(super) fn observe<S: Machine<Location = L>>(
        &mut self,
        code: &[(u32, S::Instruction)],
        step: &PathStep<'_, S>,
        frame: &Frame<L>,
    ) {
        let pc = step.point.code_location();
        let next = step
            .successors
            .iter()
            .map(|&i| code[i].0)
            .collect::<Vec<_>>();
        let action = self
            .action::<S>(pc, step, frame, &next)
            .unwrap_or(Action::Unsupported);
        self.nodes.insert(
            pc,
            Node {
                action,
                slot: step.slot_owner.is_some(),
                next,
            },
        );
    }

    fn action<S: Machine<Location = L>>(
        &self,
        pc: u32,
        step: &PathStep<'_, S>,
        frame: &Frame<L>,
        next: &[u32],
    ) -> Option<Action> {
        let flag = S::TEST_FLAG?;
        let op = S::route_op(step.instruction);
        let sem = step.semantics;
        let flow = &sem.control_flow;
        let writes_memory = || {
            sem.location_accesses.iter().any(|a| {
                a.kind == AccessKind::Write && S::memory(&a.location, &frame.values).is_some()
            })
        };
        if let Decision::Pair(pair) = self.decision
            && pc <= pair.last()
            && (step.slot_owner.is_some() || !matches!(flow.action, ControlAction::Continue))
        {
            // Neither a branch nor its slot may bypass either input.
            return None;
        }
        if step.slot_owner.is_some() {
            return (matches!(op, Op::Nop) && next.len() == 1).then_some(Action::Next);
        }
        if let Op::Branch(on_set) = op {
            let ControlAction::Transfer {
                target: ControlTarget::Direct(t),
            } = flow.action
            else {
                return None;
            };
            let taken = t.code_location();
            let fall = flow.fallthrough?.code_location();
            return (flow.delay_slot.is_none()
                && fields::required(step, flag, AccessKind::Read)
                && next.len() == 2
                && taken != fall
                && next.contains(&taken)
                && next.contains(&fall))
            .then_some(Action::Branch {
                on_set,
                taken,
                fall,
            });
        }
        if next.len() != 1 {
            return None;
        }
        if matches!(op, Op::Bra) {
            return (flow.delay_slot.as_ref()?.point.code_location() == next[0])
                .then_some(Action::Next);
        }
        if !matches!(flow.action, ControlAction::Continue) {
            return None;
        }
        let (source, update) = match self.decision {
            Decision::Pair(pair) => return pair.action(pc, step, op, writes_memory()),
            Decision::Field { source, update, .. } => (source, update),
        };
        // The existing read and update checks establish these operations.
        if pc == self.load || update.is_some_and(|u| pc == u.store) {
            return Some(Action::Next);
        }
        if sem.may_write::<S>(&source) {
            return update
                .filter(|u| pc > u.load && pc < u.store)
                .and_then(|_| S::field_delta(step.instruction, source))
                .map(|_| Action::Next);
        }
        if !sem.may_write::<S>(&flag) {
            return (!writes_memory()).then_some(Action::Next);
        }
        if !fields::test_only(step, source)
            || update
                .is_some_and(|u| pc < u.store && frame.pending_update != Some((u.load, u.delta)))
        {
            return None;
        }
        let (relation, limit, reversed) = match op {
            Op::Immediate(rel, r, k) if r == source => (rel, k, false),
            Op::Pair(rel, a, b) if a != b && (a == source || b == source) => {
                let other = if a == source { b } else { a };
                (rel, frame.values.get(&other).constant()?, b == source)
            }
            _ => return None,
        };
        Some(Action::Compare(Test {
            relation,
            limit: Some(limit),
            reversed,
        }))
    }

    pub(super) fn verify(self, entry: u32) -> Result<(), RouteError> {
        let mut stops = BTreeSet::new();
        let mut cuts = BTreeSet::from([0, 1 << 31]);
        let last_input = match self.decision {
            Decision::Field { claim, update, .. } => {
                stops.insert(claim.otherwise);
                for (range, pc) in claim.cases {
                    stops.insert(*pc);
                    cuts.insert(*range.start());
                    cuts.extend(range.end().checked_add(1));
                }
                update.map_or(self.load, |u| u.store)
            }
            Decision::Pair(pair) => {
                stops.extend([pair.claim.less, pair.claim.equal, pair.claim.greater]);
                pair.last()
            }
        };
        if self.nodes.get(&self.load).is_none_or(|n| n.slot) {
            return Err(Invalid(self.load, "expected a non-slot load"));
        }
        for &pc in &stops {
            if self.nodes.get(&pc).is_none_or(|n| n.slot) || (self.load..=last_input).contains(&pc)
            {
                return Err(Invalid(pc, "invalid destination"));
            }
        }

        // A forward sweep establishes a unique reaching comparison for
        // each branch on both edges, even when one input set is empty.
        let mut reaching = BTreeMap::from([(self.load, None)]);
        let mut inside = BTreeSet::new();
        while let Some((pc, mut flag)) = reaching.pop_first() {
            inside.insert(pc);
            let node = &self.nodes[&pc];
            match node.action {
                Action::Compare(test) => {
                    flag = Some(pc);
                    if let Some(limit) = test.limit {
                        cuts.insert(limit);
                        cuts.extend(limit.checked_add(1));
                    }
                }
                Action::Branch { .. } if flag.is_none() => {
                    return Err(Invalid(pc, "no unique reaching comparison"));
                }
                Action::Unsupported => return Err(Invalid(pc, "unproved operation or comparison")),
                _ => {}
            }
            for &dest in &node.next {
                if stops.contains(&dest) {
                    continue;
                }
                if dest <= pc {
                    return Err(Invalid(pc, "backward interior edge"));
                }
                reaching
                    .entry(dest)
                    .and_modify(|prior| {
                        if *prior != flag {
                            *prior = None;
                        }
                    })
                    .or_insert(flag);
            }
        }
        for (&pc, node) in &self.nodes {
            if !inside.contains(&pc)
                && node
                    .next
                    .iter()
                    .any(|&t| t != self.load && inside.contains(&t))
            {
                return Err(Invalid(pc, "side entry into decision"));
            }
        }
        if entry != self.load && inside.contains(&entry) {
            return Err(Invalid(entry, "entry bypasses initial load"));
        }
        let destination = |word, other| {
            let mut flag = false;
            let mut pc = self.load;
            while !stops.contains(&pc) {
                let node = &self.nodes[&pc];
                match node.action {
                    Action::Compare(test) => flag = test.holds(word, other),
                    Action::Branch {
                        on_set,
                        taken,
                        fall,
                    } => {
                        pc = if flag == on_set { taken } else { fall };
                        continue;
                    }
                    _ => {}
                }
                pc = node.next[0];
            }
            pc
        };
        let claim = match self.decision {
            Decision::Pair(pair) => return pair.verify(destination),
            Decision::Field { claim, .. } => claim,
        };
        // Every predicate and the expected PC are constant up to the next
        // cut. The sign bit separates the two signed monotone segments.
        for word in cuts {
            let expected = claim
                .cases
                .iter()
                .find(|(range, _)| range.contains(&word))
                .map_or(claim.otherwise, |(_, pc)| *pc);
            let pc = destination(word, 0);
            if pc != expected {
                return Err(RouteError::Mismatch(self.load, word, expected, pc));
            }
        }
        Ok(())
    }
}
