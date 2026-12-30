//! Whole strings on an existing native V-series graph. Keep the segmented
//! PC for control flow and use the ordinary 20-bit bus space for policy.
use super::{Repeat, is_repeat, plan};
use crate::{
    ByteSpan, MAX_ALTERNATIVES, RegisterAnalysis,
    memory::{
        MemoryProfile, Policy, Reason, Violation,
        rows::{Row, Rows},
    },
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use typed_isa_core::AccessKind;
use v30::{AnalysisPoint, CodeLocation, Instruction as I, Location as L};
mod certificate;
pub use certificate::{StringCertificate, StringState};
mod transfer;
use transfer::{Status, Transfer, directions};

mod sealed {
    use super::*;

    pub trait Profile:
        MemoryProfile<Location = L, AnalysisPoint = AnalysisPoint, CodeLocation = CodeLocation>
    {
        const NATIVE_V30: bool;
        fn as_series(ins: &Self::Instruction) -> &I;
    }

    impl Profile for v30::V30 {
        const NATIVE_V30: bool = true;
        fn as_series(ins: &I) -> &I {
            ins
        }
    }

    #[cfg(feature = "v30mz")]
    impl Profile for v30mz::V30Mz {
        const NATIVE_V30: bool = false;
        fn as_series(ins: &v30mz::Instruction) -> &I {
            ins.as_v_series()
        }
    }
}

/// Native V-series profiles supporting whole string instructions. Sealed
/// to V30 and, with its feature enabled, V30MZ.
pub trait StringProfile: sealed::Profile {}
impl<S: sealed::Profile> StringProfile for S {}

/// Direction at an independent graph entry. CLD, STD and other writes to
/// the direction flag affect subsequent instructions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Direction {
    /// DF = 0. Advance by the operand size.
    Forward,
    /// DF = 1. Retreat by the operand size.
    Backward,
}

type States = BTreeMap<Status, Rows>;

#[derive(Debug, Default)]
struct Point {
    before: States,
    after: States,
    plans: Vec<Repeat>,
    branches: [bool; 2],
}

fn numbers(states: &States, j: usize) -> Option<Vec<u32>> {
    let mut values = BTreeSet::new();
    for rows in states.values() {
        values.extend(rows.numbers(j)?);
        if values.len() > MAX_ALTERNATIVES {
            return None;
        }
    }
    (!values.is_empty()).then(|| values.into_iter().collect())
}

/// Register assignments at whole-instruction boundaries. Use graph indices
/// for queries and [Self::ordinary] to translate them to original inputs.
#[derive(Debug)]
pub struct StringAnalysis<S: StringProfile> {
    base: RegisterAnalysis<S>,
    points: Vec<Point>,
}

impl<S: StringProfile> AsRef<RegisterAnalysis<S>> for StringAnalysis<S> {
    fn as_ref(&self) -> &RegisterAnalysis<S> {
        &self.base
    }
}

impl<S: StringProfile> RegisterAnalysis<S> {
    /// Recompute from the independent entry, replacing only an admitted
    /// repeat's own edge by all its completions. An unknown entry direction
    /// explores both possibilities. Track CX and the needed segment and
    /// index registers. A count of zero requires no data address.
    ///
    /// This constructs plans without granting permissions. Assume stable
    /// instruction bytes, uninterrupted normal execution and a fixed map.
    /// Opaque exits keep their original structural boundaries.
    pub fn with_strings(
        self,
        direction: Option<Direction>,
    ) -> Result<StringAnalysis<S>, Violation> {
        let graph = self.graph();
        let items = graph.facts().instructions();
        let mut points: Vec<_> = items.iter().map(|_| Point::default()).collect();
        let mut work = VecDeque::new();
        for dir in directions(direction) {
            let status = Status::entry(dir, &self.locations, &self.entry);
            let mut seed = self.entry.clone();
            status.install(&self.locations, &mut seed);
            points[0]
                .before
                .entry(status)
                .or_default()
                .add(seed.clone());
            work.push_back((0, status, seed));
        }

        while let Some((i, status, row)) = work.pop_front() {
            let item = &items[i];
            let instruction = &self.instructions[i];
            let op = S::as_series(instruction);
            let step = Transfer::<S> {
                instruction,
                point: &item.point,
                facts: &item.semantics,
                locations: &self.locations,
                status,
                row: &row,
            };
            let repeat = if is_repeat(op) {
                let input = graph.input_index(i).expect("structural point");
                let p = plan(op, &item.point, S::NATIVE_V30, |l| step.read(l)).map_err(
                    |(operand, kind, error)| Violation::Operand {
                        input,
                        operand,
                        kind,
                        reason: Reason::Address(error),
                    },
                )?;
                if !points[i].plans.contains(&p) {
                    points[i].plans.push(p);
                }
                Some(p)
            } else {
                None
            };
            let taken = step.decision();
            if let Some(direction) = taken {
                points[i].branches[usize::from(direction)] = true;
            } else {
                points[i].branches = [true; 2];
            }
            step.propagate(repeat, |out, next| {
                points[i].after.entry(out).or_default().add(next.clone());
                for &dest in graph.successors(i).expect("structural point") {
                    if (repeat.is_some() && dest == i)
                        || !step.follows(taken, items[dest].point.location)
                    {
                        continue;
                    }
                    let rows = points[dest].before.entry(out).or_default();
                    if let Some(value) = rows.add(next.clone()) {
                        work.push_back((dest, out, value));
                    }
                }
            });
        }
        Ok(StringAnalysis { base: self, points })
    }
}

impl<S: StringProfile> StringAnalysis<S> {
    /// Original structural graph, including repeat edges and opaque exits.
    pub fn ordinary(&self) -> &RegisterAnalysis<S> {
        &self.base
    }

    /// Distinct admitted plans, including zero-count repeats. Ordinary
    /// and unreachable instructions have no plans.
    pub fn plans(&self, index: usize) -> Option<&[Repeat]> {
        Some(&self.points.get(index)?.plans)
    }

    /// Whether a possible arrival reaches this index. Invalid indices
    /// return false.
    pub fn reachable(&self, index: usize) -> bool {
        self.points.get(index).is_some_and(|p| !p.before.is_empty())
    }

    /// Shared direction of a supported Jcc or LOOP branch. Unknown,
    /// mixed, unreachable and non-branch cases return None.
    pub fn branch_taken(&self, index: usize) -> Option<bool> {
        match self.points.get(index)?.branches {
            [true, false] => Some(false),
            [false, true] => Some(true),
            _ => None,
        }
    }

    /// Sorted constants before the first iteration or ordinary instruction.
    /// Unknowns, unavailable locations, absent or unreachable indices and
    /// unions beyond [MAX_ALTERNATIVES] return None.
    pub fn values_before(&self, index: usize, location: &L) -> Option<Vec<u32>> {
        let j = self.base.locations.iter().position(|l| l == location)?;
        numbers(&self.points.get(index)?.before, j)
    }

    /// As [Self::values_before] after any legal completion. A comparison
    /// with more than [MAX_ALTERNATIVES] legal lengths widens the count
    /// and modified indices. The final equality and borrow flags retain
    /// their joint constraints and the plan keeps all access obligations.
    pub fn values_after(&self, index: usize, location: &L) -> Option<Vec<u32>> {
        let j = self.base.locations.iter().position(|l| l == location)?;
        numbers(&self.points.get(index)?.after, j)
    }

    /// Check every possible stream event and ordinary operand in the
    /// 20-bit bus space. The operand of a repeat is its zero-based event
    /// ordinal, including separate parts of a wrapping access.
    pub fn verify_memory(&self, policy: &Policy<'_>) -> Result<(), Violation> {
        self.verify_with(policy, |_, _, _| Ok(()))
    }

    pub(in crate::memory) fn verify_with<E: From<Violation>>(
        &self,
        policy: &Policy<'_>,
        mut write: impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<(), E> {
        for (i, point) in self.points.iter().enumerate() {
            let input = self.base.graph().input_index(i).expect("structural point");
            if point.plans.is_empty() {
                for rows in point.before.values() {
                    for row in &rows.values {
                        let ops = S::operands_with(&self.base, i, |l| {
                            row[self.base.locations.iter().position(|r| r == l)?]
                        })
                        .ok_or(Violation::Missing { input })?;
                        policy.check_operands(input, &ops, &mut write)?;
                    }
                }
            }
            for p in &point.plans {
                for (operand, event) in p.events().enumerate() {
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
                        write(input, operand, event.access.bytes)?;
                    }
                }
            }
        }
        Ok(())
    }
}
