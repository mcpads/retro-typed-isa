//! Propagate ordinary guards and whole-instruction repeat exits together.
//! Only repeat profiles without delay slots or delayed writes participate.
use super::{Block, Exit, RepeatProfile, Row, Rows, for_each_exit, record_block, verify_blocks};
use crate::{
    ByteSpan, MAX_ALTERNATIVES, RegisterAnalysis,
    guarded::assignments,
    memory::{Policy, Violation},
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    hash::Hash,
};
use typed_isa_core::{DirectControlKind, LocatedPoint};

mod certificate;
pub use certificate::{GuardedRepeatCertificate, GuardedRepeatState};
#[cfg(all(kani, feature = "z80-core"))]
mod proofs;
#[cfg(test)]
mod tests;

type Assignments = BTreeMap<u8, Rows>;

#[derive(Debug, Default)]
struct Point {
    before: Assignments,
    after: Assignments,
    blocks: Vec<Block>,
    executing: u16,
    branches: [bool; 2],
}

impl Point {
    fn arrive(&mut self, index: usize, flags: u8, row: Row, work: &mut VecDeque<(usize, u8, Row)>) {
        if let Some(value) = self.before.entry(flags).or_default().add(row) {
            work.push_back((index, flags, value));
        }
    }

    fn flags(&self) -> u16 {
        self.before.keys().fold(0, |mask, f| mask | (1 << f))
    }
}

fn numbers(states: &Assignments, j: usize) -> Option<Vec<u32>> {
    let values = states
        .values()
        .flat_map(|rows| &rows.values)
        .map(|row| row[j])
        .collect::<Option<BTreeSet<_>>>()?;
    (!values.is_empty() && values.len() <= MAX_ALTERNATIVES).then(|| values.into_iter().collect())
}

/// Correlated register assignments for each possible set of control flags.
/// Construct with [RegisterAnalysis::with_guarded_repeats]. All queries use
/// graph indices, including for a permuted instruction inventory.
#[derive(Debug)]
pub struct GuardedRepeatAnalysis<S: RepeatProfile> {
    base: RegisterAnalysis<S>,
    points: Vec<Point>,
}

impl<S: RepeatProfile> AsRef<RegisterAnalysis<S>> for GuardedRepeatAnalysis<S> {
    fn as_ref(&self) -> &RegisterAnalysis<S> {
        &self.base
    }
}

impl<S: RepeatProfile> RegisterAnalysis<S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Recompute from the independent entry under all control flags.
    /// Follow possible branches, replacing only a repeat's internal edge
    /// with its complete set of exits. Every reachable repeat requires
    /// known count and address inputs before its first iteration.
    ///
    /// Assumes stable instructions and mapping and uninterrupted normal
    /// completion. No opaque continuations are inferred. To check logical
    /// permissions call [GuardedRepeatAnalysis::verify_memory].
    pub fn with_guarded_repeats(self) -> Result<GuardedRepeatAnalysis<S>, Violation> {
        let graph = self.graph();
        let items = graph.facts().instructions();
        let mut points: Vec<_> = items.iter().map(|_| Point::default()).collect();
        let mut work = VecDeque::new();
        for flags in assignments(S::ENTRY) {
            let seed = self
                .locations
                .iter()
                .zip(&self.entry)
                .map(|(l, &v)| S::flag_value(flags, l).or(v))
                .collect();
            points[0].arrive(0, flags, seed, &mut work);
        }

        while let Some((i, flags, row)) = work.pop_front() {
            let item = &items[i];
            let ins = &self.instructions[i];
            let read = |l: &S::Location| {
                S::flag_value(flags, l)
                    .or_else(|| row[self.locations.iter().position(|r| r == l)?])
            };
            let execute = S::executes(ins, flags);
            let plan = if execute {
                points[i].executing |= 1 << flags;
                let input = graph.input_index(i).expect("structural point");
                record_block::<S>(input, ins, &item.point, read, &mut points[i].blocks)?
            } else {
                None
            };

            let flow = &item.semantics.control_flow;
            let target = flow.action.direct_transfer();
            let mut taken = None;
            if plan.is_none()
                && flow.fallthrough.is_some()
                && matches!(target, Some((_, DirectControlKind::Transfer)))
            {
                taken = if execute {
                    S::branch(ins, flags, read)
                } else {
                    Some(false)
                };
                if let Some(direction) = taken {
                    points[i].branches[usize::from(direction)] = true;
                } else {
                    points[i].branches = [true; 2];
                }
            }
            let follows = |dest: usize| {
                if plan.is_some() {
                    return dest != i;
                }
                let Some(direction) = taken else { return true };
                let pc = items[dest].point.code_location();
                let direct = target.is_some_and(|(p, _)| p.code_location() == pc);
                let sequential = flow
                    .fallthrough
                    .as_ref()
                    .is_some_and(|p| p.code_location() == pc);
                // Keep shared destinations and any unclassified edge.
                direct == sequential || direct == direction
            };

            for_each_exit(plan, |exit: Option<Exit>| {
                let domain = if plan.is_some() {
                    u32::from(S::exit_flags(ins, flags, exit))
                } else if execute {
                    S::next_flags(ins, &item.point, &item.semantics, flags, read)
                } else {
                    1 << flags
                };
                let mut next = row.clone();
                if execute {
                    for (cell, l) in next.iter_mut().zip(&self.locations) {
                        if S::flag_value(flags, l).is_some() || !item.semantics.may_write::<S>(l) {
                            continue;
                        }
                        *cell = if plan.is_some() {
                            exit.and_then(|state| S::project(state, l))
                        } else {
                            S::written(ins, &item.point, &item.semantics, flags, l, read)
                        };
                    }
                }
                for out in assignments(domain) {
                    for (cell, l) in next.iter_mut().zip(&self.locations) {
                        if let Some(bit) = S::flag_value(out, l) {
                            *cell = Some(bit);
                        }
                    }
                    points[i].after.entry(out).or_default().add(next.clone());
                    for &dest in graph.successors(i).expect("structural point") {
                        if follows(dest) {
                            points[dest].arrive(dest, out, next.clone(), &mut work);
                        }
                    }
                }
            });
        }
        Ok(GuardedRepeatAnalysis { base: self, points })
    }
}

impl<S: RepeatProfile> GuardedRepeatAnalysis<S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Original structural graph, inventory indices and one-step facts.
    pub fn ordinary(&self) -> &RegisterAnalysis<S> {
        &self.base
    }

    /// Distinct complete transfers. Empty for an ordinary or unreachable
    /// instruction. Widening never truncates a block's set of lengths.
    pub fn blocks(&self, index: usize) -> Option<&[Block]> {
        Some(&self.points.get(index)?.blocks)
    }

    /// Whether the graph index has a possible arrival. Invalid indices
    /// return false.
    pub fn reachable(&self, index: usize) -> bool {
        self.points.get(index).is_some_and(|p| !p.before.is_empty())
    }

    /// Incoming assignments as a mask. Bit numbers are `8*S + 4*Z + 2*C + P/V`
    /// on Z80 and `8*N + 4*Z + 2*C + V` on W65C816. Unreachable
    /// points have mask zero. Invalid indices return None.
    pub fn flags_before(&self, index: usize) -> Option<u16> {
        Some(self.points.get(index)?.flags())
    }

    /// Whether all arrivals execute or all skip the instruction. Mixed,
    /// unreachable and invalid points return None. A skipped Z80 conditional
    /// call or return leaves the stack unchanged.
    pub fn executes(&self, index: usize) -> Option<bool> {
        let p = self.points.get(index)?;
        match (p.executing != 0, p.flags() != p.executing) {
            (true, false) => Some(true),
            (false, true) => Some(false),
            _ => None,
        }
    }

    /// Direction shared by every arrival at a conditional direct branch.
    /// None on repeats, unknown or mixed outcomes and absent branches.
    pub fn branch_taken(&self, index: usize) -> Option<bool> {
        match self.points.get(index)?.branches {
            [true, false] => Some(false),
            [false, true] => Some(true),
            _ => None,
        }
    }

    /// Sorted values before any iteration. Unknowns, untracked locations,
    /// invalid or unreachable points and unions over [MAX_ALTERNATIVES]
    /// return None. Each flag assignment has its own bound on register rows.
    pub fn values_before(&self, index: usize, location: &S::Location) -> Option<Vec<u32>> {
        let j = self.base.locations.iter().position(|l| l == location)?;
        numbers(&self.points.get(index)?.before, j)
    }

    /// As [Self::values_before] on completion, including skipped paths.
    /// Searches over [MAX_ALTERNATIVES] lengths lose written register
    /// values but retain the possible control flags.
    pub fn values_after(&self, index: usize, location: &S::Location) -> Option<Vec<u32>> {
        let j = self.base.locations.iter().position(|l| l == location)?;
        numbers(&self.points.get(index)?.after, j)
    }

    /// Check all executing ordinary operands and every possible repeat
    /// byte. Repeat operand indices are zero-based chronological events.
    pub fn verify_memory(&self, policy: &Policy<'_>) -> Result<(), Violation> {
        self.verify_with(policy, |_, _, _| Ok(()))
    }

    pub(in crate::memory) fn verify_with<E: From<Violation>>(
        &self,
        policy: &Policy<'_>,
        mut check_write: impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<(), E> {
        for (i, point) in self.points.iter().enumerate() {
            let input = self.base.graph().input_index(i).expect("structural point");
            if !point.blocks.is_empty() {
                verify_blocks(input, &point.blocks, policy, &mut check_write)?;
                continue;
            }
            for (&flags, rows) in &point.before {
                if point.executing & (1 << flags) == 0 {
                    continue;
                }
                for row in &rows.values {
                    let operands = S::operands_with(&self.base, i, |l| {
                        S::flag_value(flags, l)
                            .or_else(|| row[self.base.locations.iter().position(|r| r == l)?])
                    })
                    .ok_or(Violation::Missing { input })?;
                    policy.check_operands(input, &operands, &mut check_write)?;
                }
            }
        }
        Ok(())
    }
}
