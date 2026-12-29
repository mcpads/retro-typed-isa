//! Cover complete repeat instructions before propagating their exits.
//! Ordinary graph facts remain available through the original analysis.
use super::{Block, Exit, Policy};
use crate::{
    ByteSpan, MAX_ALTERNATIVES, RegisterAnalysis,
    guarded::GuardedProfile,
    memory::{MemoryProfile, Reason, Violation},
};
use std::{
    collections::{BTreeSet, VecDeque},
    hash::Hash,
};
use typed_isa_core::{AccessKind, LocatedPoint};

mod certificate;
mod cpu;
mod guarded;
pub use certificate::{RepeatCertificate, RepeatState};
pub use guarded::{GuardedRepeatAnalysis, GuardedRepeatCertificate, GuardedRepeatState};

/// Profiles with whole-instruction exits and no pending delay results.
/// The implementation is sealed to the supported Z80 and W65C816 profiles.
pub trait RepeatProfile: GuardedProfile + cpu::Model {}
impl<S: GuardedProfile + cpu::Model> RepeatProfile for S {}

type Row = Vec<Option<u32>>;

// Keep assignments together across a join so two bytes of different
// Z80 pairs are never silently recombined. Once widened, only forget
// constants. This bounds the work even for outer loops.
#[derive(Debug, Default)]
struct Rows {
    values: BTreeSet<Row>,
    widened: bool,
}

fn merge(row: &mut [Option<u32>], incoming: &[Option<u32>]) {
    for (value, other) in row.iter_mut().zip(incoming) {
        if value != other {
            *value = None;
        }
    }
}

impl Rows {
    // Return the new obligation, if any.
    fn add(&mut self, mut row: Row) -> Option<Row> {
        if self.widened {
            let previous = self.values.first().unwrap();
            merge(&mut row, previous);
            if row == *previous {
                return None;
            }
            self.values.clear();
        } else if self.values.len() == MAX_ALTERNATIVES && !self.values.contains(&row) {
            for old in &self.values {
                merge(&mut row, old);
            }
            self.values.clear();
            self.widened = true;
        }
        self.values.insert(row.clone()).then_some(row)
    }

    fn numbers(&self, j: usize) -> Option<Vec<u32>> {
        let values = self
            .values
            .iter()
            .map(|row| row[j])
            .collect::<Option<BTreeSet<_>>>()?;
        Some(values.into_iter().collect())
    }
}

#[derive(Debug, Default)]
struct Point {
    before: Rows,
    after: Rows,
    blocks: Vec<Block>,
}

/// Data on entry to the first iteration and on completion of a whole
/// instruction. Construct with [RegisterAnalysis::with_repeats].
#[derive(Debug)]
pub struct RepeatAnalysis<S: RepeatProfile> {
    base: RegisterAnalysis<S>,
    points: Vec<Point>,
}

impl<S: RepeatProfile> AsRef<RegisterAnalysis<S>> for RepeatAnalysis<S> {
    fn as_ref(&self) -> &RegisterAnalysis<S> {
        &self.base
    }
}

// Ordinary instructions run once. A long search still checks every
// read, but all possibly written values widen on its continuation.
fn for_each_exit(plan: Option<Block>, mut emit: impl FnMut(Option<Exit>)) {
    if let Some(block) = plan {
        let lengths = block.lengths();
        if lengths.end() - lengths.start() < MAX_ALTERNATIVES as u32 {
            for count in lengths {
                emit(block.exit(count));
            }
            return;
        }
    }
    emit(None);
}

// A single instruction can have multiple entry assignments and flags,
// but identical plans impose the same chronological obligations.
fn record_block<S: RepeatProfile>(
    input: usize,
    ins: &S::Instruction,
    point: &S::AnalysisPoint,
    read: impl Fn(&S::Location) -> Option<u32> + Copy,
    blocks: &mut Vec<Block>,
) -> Result<Option<Block>, Violation> {
    let plan = S::block(ins, point, read).map_err(|(kind, error)| Violation::Operand {
        input,
        operand: usize::from(kind == AccessKind::Write),
        kind,
        reason: Reason::Address(error),
    })?;
    if let Some(block) = plan
        && !blocks.contains(&block)
    {
        blocks.push(block);
    }
    Ok(plan)
}

fn verify_blocks<E: From<Violation>>(
    input: usize,
    blocks: &[Block],
    policy: &Policy<'_>,
    check_write: &mut impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
) -> Result<(), E> {
    for block in blocks {
        for (operand, event) in block.events().enumerate() {
            let kind = event.access.kind;
            policy
                .check(event.access)
                .map_err(|reason| Violation::Operand {
                    input,
                    operand,
                    kind,
                    reason,
                })?;
            if kind == AccessKind::Write {
                check_write(input, operand, event.access.bytes)?;
            }
        }
    }
    Ok(())
}

impl<S: RepeatProfile> RegisterAnalysis<S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Recompute registers from the original entry. Replace only the
    /// internal repeat edge with all legal exits. Require every address
    /// and count needed to construct a [Block] at every arrival.
    ///
    /// This does not check permissions. Supply stable instruction bytes
    /// and mapping throughout uninterrupted, normally completing execution.
    /// Calls and other opaque exits retain the ordinary graph boundaries.
    pub fn with_repeats(self) -> Result<RepeatAnalysis<S>, Violation> {
        let graph = self.graph();
        let items = graph.facts().instructions();
        let mut points: Vec<_> = items.iter().map(|_| Point::default()).collect();
        let seed = self.entry.clone();
        points[0].before.add(seed.clone());
        let mut work = VecDeque::from([(0, seed)]);
        while let Some((i, row)) = work.pop_front() {
            let input = graph.input_index(i).unwrap();
            let item = &items[i];
            let ins = &self.instructions[i];
            let read = |l: &S::Location| row[self.locations.iter().position(|r| r == l)?];
            let plan = record_block::<S>(input, ins, &item.point, read, &mut points[i].blocks)?;
            for_each_exit(plan, |exit| {
                let next = self
                    .locations
                    .iter()
                    .enumerate()
                    .map(|(j, l)| {
                        if !item.semantics.may_write::<S>(l) {
                            row[j]
                        } else if plan.is_some() {
                            exit.and_then(|state| S::project(state, l))
                        } else {
                            crate::written_constant::<S>(ins, &item.point, &item.semantics, l, read)
                        }
                    })
                    .collect::<Row>();
                points[i].after.add(next.clone());
                for &dest in graph.successors(i).unwrap() {
                    if plan.is_some() && i == dest {
                        continue;
                    }
                    if let Some(value) = points[dest].before.add(next.clone()) {
                        work.push_back((dest, value));
                    }
                }
            });
        }
        Ok(RepeatAnalysis { base: self, points })
    }
}

impl<S: RepeatProfile> RepeatAnalysis<S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Original graph, inventory indices and conservative one-step facts.
    pub fn ordinary(&self) -> &RegisterAnalysis<S> {
        &self.base
    }

    /// Distinct whole transfers at a graph index. Empty for an ordinary
    /// instruction. Each block retains its full range of completion counts
    /// even if downstream registers have widened.
    pub fn blocks(&self, index: usize) -> Option<&[Block]> {
        Some(&self.points.get(index)?.blocks)
    }

    /// Sorted distinct values before the first iteration or ordinary
    /// instruction. Unknowns, untracked locations and bad indices return None.
    pub fn values_before(&self, index: usize, location: &S::Location) -> Option<Vec<u32>> {
        self.points
            .get(index)?
            .before
            .numbers(self.base.locations.iter().position(|l| l == location)?)
    }

    /// As [Self::values_before], after any legal completion. For more than
    /// [MAX_ALTERNATIVES] distinct search lengths all written values widen.
    pub fn values_after(&self, index: usize, location: &S::Location) -> Option<Vec<u32>> {
        self.points
            .get(index)?
            .after
            .numbers(self.base.locations.iter().position(|l| l == location)?)
    }

    /// Authorize ordinary accesses and every possible repeat event. The
    /// operand number on a repeat is its zero-based chronological event.
    pub fn verify_memory(&self, policy: &Policy<'_>) -> Result<(), Violation> {
        self.verify_with(policy, |_, _, _| Ok(()))
    }

    pub(in crate::memory) fn verify_with<E: From<Violation>>(
        &self,
        policy: &Policy<'_>,
        mut check_write: impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<(), E> {
        for (i, point) in self.points.iter().enumerate() {
            let input = self.base.graph().input_index(i).unwrap();
            if point.blocks.is_empty() {
                for row in &point.before.values {
                    let operands = S::operands_with(&self.base, i, |l| {
                        row[self.base.locations.iter().position(|r| r == l)?]
                    })
                    .ok_or(Violation::Missing { input })?;
                    policy.check_operands(input, &operands, &mut check_write)?;
                }
            }
            verify_blocks(input, &point.blocks, policy, &mut check_write)?;
        }
        Ok(())
    }
}

#[cfg(kani)]
mod proofs;
