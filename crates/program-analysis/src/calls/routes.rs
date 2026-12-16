//! First destinations of a word dispatch on an already checked SuperH graph.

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
    #[error("field route at {0:#010x}: {1}")]
    Invalid(u32, &'static str),
    /// Load PC, tested word, expected first PC, actual first PC.
    #[error("field route at {0:#010x}: input {1:#010x} expected {2:#010x}, reached {3:#010x}")]
    Mismatch(u32, u32, u32, u32),
}

use RouteError::Invalid;

#[derive(Clone, Copy)]
pub(super) enum Relation {
    Eq,
    Ge,
    Gt,
    Hs,
    Hi,
}

pub(super) enum Op<L> {
    Immediate(Relation, L, u32),
    Pair(Relation, L, L),
    Branch(bool),
    Bra,
    Nop,
    Other,
}

macro_rules! superh {
    ($isa:ident, $reg:path) => {
        fn route_op(i: &Self::Instruction) -> super::routes::Op<Self::Location> {
            use super::routes::{Op, Relation::*};
            use $isa::Instruction::*;
            match *i {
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
pub(super) use superh;

#[derive(Clone, Copy)]
struct Test {
    relation: Relation,
    limit: u32,
    reversed: bool,
}

impl Test {
    fn holds(self, word: u32) -> bool {
        let (a, b) = if self.reversed {
            (self.limit, word)
        } else {
            (word, self.limit)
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

pub(super) struct Check<'a, L> {
    claim: FieldRoutes<'a>,
    load: u32,
    source: L,
    update: Option<FieldUpdate>,
    nodes: BTreeMap<u32, Node>,
}

pub(super) fn checks<'a, S: Machine>(
    f: &Function<'a, S::Instruction, S::Location>,
) -> Result<Vec<Check<'a, S::Location>>, RouteError> {
    let mut seen = BTreeSet::new();
    let mut checks = Vec::new();
    for &claim in f.routes {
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
                *f.updates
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
            claim,
            load,
            source: read.destination,
            update,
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
        // The existing read and update checks establish these operations.
        if pc == self.load || self.update.is_some_and(|u| pc == u.store) {
            return Some(Action::Next);
        }
        if sem.may_write::<S>(&self.source) {
            return self
                .update
                .filter(|u| pc > u.load && pc < u.store)
                .and_then(|_| S::field_delta(step.instruction, self.source))
                .map(|_| Action::Next);
        }
        if !sem.may_write::<S>(&flag) {
            return (!sem.location_accesses.iter().any(|a| {
                a.kind == AccessKind::Write && S::memory(&a.location, &frame.values).is_some()
            }))
            .then_some(Action::Next);
        }
        if !fields::test_only(step, self.source)
            || self
                .update
                .is_some_and(|u| pc < u.store && frame.pending_update != Some((u.load, u.delta)))
        {
            return None;
        }
        let (relation, limit, reversed) = match op {
            Op::Immediate(rel, r, k) if r == self.source => (rel, k, false),
            Op::Pair(rel, a, b) if a != b && (a == self.source || b == self.source) => {
                let other = if a == self.source { b } else { a };
                (rel, frame.values.get(&other).constant()?, b == self.source)
            }
            _ => return None,
        };
        Some(Action::Compare(Test {
            relation,
            limit,
            reversed,
        }))
    }

    pub(super) fn verify(self, entry: u32) -> Result<(), RouteError> {
        let mut stops = BTreeSet::from([self.claim.otherwise]);
        let mut cuts = BTreeSet::from([0, 1 << 31]);
        for (range, pc) in self.claim.cases {
            stops.insert(*pc);
            cuts.insert(*range.start());
            cuts.extend(range.end().checked_add(1));
        }
        if self.nodes.get(&self.load).is_none_or(|n| n.slot) {
            return Err(Invalid(self.load, "expected a non-slot load"));
        }
        for &pc in &stops {
            if self.nodes.get(&pc).is_none_or(|n| n.slot)
                || (self.load..=self.update.map_or(self.load, |u| u.store)).contains(&pc)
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
                    cuts.insert(test.limit);
                    cuts.extend(test.limit.checked_add(1));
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
                return Err(Invalid(pc, "side entry into field decision"));
            }
        }
        if entry != self.load && inside.contains(&entry) {
            return Err(Invalid(entry, "entry bypasses field load"));
        }
        // Every predicate and the expected PC are constant up to the next
        // cut. The sign bit separates the two signed monotone segments.
        for word in cuts {
            let expected = self
                .claim
                .cases
                .iter()
                .find(|(range, _)| range.contains(&word))
                .map_or(self.claim.otherwise, |(_, pc)| *pc);
            let mut flag = false;
            let mut pc = self.load;
            while !stops.contains(&pc) {
                let node = &self.nodes[&pc];
                match node.action {
                    Action::Compare(test) => flag = test.holds(word),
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
            if pc != expected {
                return Err(RouteError::Mismatch(self.load, word, expected, pc));
            }
        }
        Ok(())
    }
}
