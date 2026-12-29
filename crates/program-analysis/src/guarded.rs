//! Opt-in propagation along feasible control edges.
//!
//! `RegisterAnalysis::guarded` retains a separate set of possible register
//! values for each assignment of control flags. Skipped ARM instructions
//! keep registers and flags unchanged. A delayed branch selects its edge
//! before the slot and forwards the slot's effects along that edge.
//!
//! All queries take graph indices, even for a graph built from a permuted
//! inventory. The original structural graph, its opaque exits and the
//! unrefined register and memory checks remain available unchanged.
//! Only normally completing instructions are covered. A missing successor
//! at a call, exception or other opaque transfer is never reconstructed.

use crate::{
    MAX_ALTERNATIVES, RegisterAnalysis, Tracked, Value, choices,
    memory::{MemoryProfile, Operand, Policy, Violation},
};
use std::{collections::VecDeque, hash::Hash};
use typed_isa_core::{DirectControlKind, LocatedPoint, ProfileSemantics};

#[cfg(feature = "arm7tdmi")]
mod arm;
#[cfg(any(
    feature = "rp2a03",
    feature = "w65c816",
    feature = "sh2",
    feature = "sh4"
))]
mod status;
mod transfer;

#[cfg(kani)]
mod proofs;

// Only for profiles with retained instructions, immediate register writes
// and a complete operands_with implementation. Neither memory results nor
// opaque resumptions are assumed. The ARM flag rule needs the *incoming* C.
trait Guard: MemoryProfile {
    const ENTRY: u16 = u16::MAX;

    fn flag_value(flags: u8, location: &Self::Location) -> Option<u32>;

    fn executes(_ins: &Self::Instruction, _flags: u8) -> bool {
        true
    }

    // Asked only for conditional direct, non-linking transfers.
    fn taken(ins: &Self::Instruction, flags: u8) -> Option<bool> {
        Some(Self::executes(ins, flags))
    }

    fn next_flags(
        ins: &Self::Instruction,
        point: &Self::AnalysisPoint,
        facts: &ProfileSemantics<Self>,
        flags: u8,
        read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> u16;

    // Called only on executing paths, for locations with a possible write.
    fn written(
        ins: &Self::Instruction,
        point: &Self::AnalysisPoint,
        facts: &ProfileSemantics<Self>,
        _flags: u8,
        location: &Self::Location,
        read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> Option<u32> {
        crate::written_constant::<Self>(ins, point, facts, location, read)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Key {
    flags: u8,
    // At a slot this is the outcome sampled by its owner. Never use
    // the slot's own output flags to select the owner's destination.
    pending: Option<bool>,
}

#[derive(Debug)]
struct Arrival {
    key: Key,
    values: Vec<Tracked>,
    queued: bool,
}

#[derive(Debug, Default)]
struct Point {
    before: Vec<Arrival>,
    after: Option<Vec<Tracked>>,
    flags: u16,
    executing: u16,
    branches: [bool; 2],
}

fn join(old: &mut [Tracked], incoming: &[Tracked]) -> bool {
    let mut changed = false;
    for (dest, src) in old.iter_mut().zip(incoming) {
        changed |= dest.join(src);
    }
    changed
}

impl Point {
    fn arrive(
        &mut self,
        index: usize,
        key: Key,
        values: &[Tracked],
        work: &mut VecDeque<(usize, usize)>,
    ) {
        if let Some((j, row)) = self
            .before
            .iter_mut()
            .enumerate()
            .find(|(_, r)| r.key == key)
        {
            if join(&mut row.values, values) && !row.queued {
                work.push_back((index, j));
                row.queued = true;
            }
        } else {
            self.flags |= 1 << key.flags;
            work.push_back((index, self.before.len()));
            self.before.push(Arrival {
                key,
                values: values.to_vec(),
                queued: true,
            });
        }
    }

    fn record_output(&mut self, values: &[Tracked]) {
        if let Some(after) = &mut self.after {
            join(after, values);
        } else {
            self.after = Some(values.to_vec());
        }
    }
}

impl Key {
    // The base graph already checked actual edges. A conditional with identical
    // destinations has a single structural edge belonging to both alternatives.
    fn successor<P: LocatedPoint>(
        self,
        flags: u8,
        branch: Option<bool>,
        to_slot: bool,
        target: Option<&P>,
        fallthrough: Option<&P>,
        destination: &P,
    ) -> Option<Key> {
        if to_slot {
            return Some(Key {
                flags,
                pending: branch,
            });
        }
        // A slot can establish the outgoing processor context (e.g.
        // SH-4 FPSCR). Match the role of an existing structural edge
        // by unique code location, retaining the composed graph point.
        let address = destination.code_location();
        let direct = target.is_some_and(|p| p.code_location() == address);
        let sequential = fallthrough.is_some_and(|p| p.code_location() == address);
        match self.pending.or(branch) {
            // Drop only a uniquely identified opposite arm. If the
            // structural edge cannot be classified it stays possible.
            Some(true) if sequential && !direct => None,
            Some(false) if direct && !sequential => None,
            _ => Some(Key {
                flags,
                pending: None,
            }),
        }
    }
}

fn analyze<S: Guard>(base: &RegisterAnalysis<S>) -> GuardedAnalysis<'_, S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    let graph = base.graph();
    let items = graph.facts().instructions();
    let mut points: Vec<_> = items.iter().map(|_| Point::default()).collect();
    let mut work = VecDeque::new();
    for flags in assignments(S::ENTRY) {
        let values: Vec<_> = base
            .locations
            .iter()
            .zip(&base.entry)
            .map(|(l, &v)| tracked(S::flag_value(flags, l).or(v)))
            .collect();
        points[0].arrive(
            0,
            Key {
                flags,
                pending: None,
            },
            &values,
            &mut work,
        );
    }

    while let Some((index, j)) = work.pop_front() {
        let owner = graph.slot_owner(index);
        let flow = &items[owner.unwrap_or(index)].semantics.control_flow;
        let target = flow.action.direct_transfer();
        let row = &mut points[index].before[j];
        row.queued = false;
        let key = row.key;
        let flags = key.flags;
        let ins = &base.instructions[index];
        let taken = if owner.is_none()
            && flow.fallthrough.is_some()
            && matches!(target, Some((_, DirectControlKind::Transfer)))
        {
            S::taken(ins, flags)
        } else {
            None
        };
        let execute = S::executes(ins, flags);
        let outcomes = transfer::step(base, index, row, execute);
        if execute {
            points[index].executing |= 1 << flags;
        }
        if let Some(direction) = taken {
            points[index].branches[usize::from(direction)] = true;
        }

        for (mut output, next_flags) in outcomes {
            for next in assignments(next_flags) {
                // Tracked status bits are views of the destination assignment.
                // Update them together, after every producer read the old state.
                for (value, location) in output.iter_mut().zip(&base.locations) {
                    if let Some(bit) = S::flag_value(next, location) {
                        *value = tracked(Some(bit));
                    }
                }
                points[index].record_output(&output);
                for &dest in graph.successors(index).expect("graph instruction") {
                    let to_slot = graph.slot_owner(dest) == Some(index);
                    if let Some(successor) = key.successor(
                        next,
                        taken,
                        to_slot,
                        target.map(|(point, _)| point),
                        flow.fallthrough.as_ref(),
                        &items[dest].point,
                    ) {
                        points[dest].arrive(dest, successor, &output, &mut work);
                    }
                }
            }
        }
    }
    GuardedAnalysis {
        base,
        points,
        flag_value: S::flag_value,
    }
}

fn assignments(mut set: u16) -> impl Iterator<Item = u8> {
    std::iter::from_fn(move || {
        if set == 0 {
            return None;
        }
        let bit = set.trailing_zeros() as u8;
        set &= set - 1;
        Some(bit)
    })
}

// Reuse the same bounded unions as ordinary analysis. The guarded view
// tracks numbers only. Provenance remains a query on the structural graph.
fn tracked(constant: Option<u32>) -> Tracked {
    Tracked::new(Value {
        constant,
        definitions: Default::default(),
    })
}

/// Refined register and memory facts for one independent graph entry.
/// Unknown registers and unsupported effects do not remove any possible
/// execution. Joins may lose correlations between different registers.
#[derive(Debug)]
pub struct GuardedAnalysis<'a, S: MemoryProfile> {
    base: &'a RegisterAnalysis<S>,
    points: Vec<Point>,
    flag_value: fn(u8, &S::Location) -> Option<u32>,
}

impl<S: MemoryProfile> GuardedAnalysis<'_, S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Does the graph index have at least one possible arrival? A skipped
    /// ARM instruction still has an arrival. Invalid indices return false.
    pub fn reachable(&self, index: usize) -> bool {
        self.flags_before(index).is_some_and(|flags| flags != 0)
    }

    /// Bitset of possible incoming assignments, including backedges.
    /// ARM and MOS use bit `8*N + 4*Z + 2*C + V`. SuperH uses bit `T`.
    /// An unreachable instruction has zero bits. An invalid index has none.
    pub fn flags_before(&self, index: usize) -> Option<u16> {
        Some(self.points.get(index)?.flags)
    }

    /// Whether the instruction executes on every arrival or is always
    /// skipped. Mixed, unreachable and invalid cases return None.
    /// A SuperH or MOS branch executes on both outcomes. Query
    /// [Self::branch_taken] for its direction.
    pub fn executes(&self, index: usize) -> Option<bool> {
        let p = self.points.get(index)?;
        match (p.executing != 0, p.flags != p.executing) {
            (true, false) => Some(true),
            (false, true) => Some(false),
            _ => None,
        }
    }

    /// Direction shared by every arrival at a supported conditional
    /// direct branch. A slot, unreachable point, unrecognized instruction
    /// or mixed decision returns None.
    pub fn branch_taken(&self, index: usize) -> Option<bool> {
        match self.points.get(index)?.branches {
            [true, false] => Some(false),
            [false, true] => Some(true),
            _ => None,
        }
    }

    /// Sorted alternatives for a tracked location at all arrivals.
    /// None for an absent or unreachable point, unknown or untracked
    /// location, or a union beyond [MAX_ALTERNATIVES].
    pub fn values_before(&self, index: usize, location: &S::Location) -> Option<Vec<u32>> {
        let p = self.points.get(index)?;
        let j = self.base.locations.iter().position(|l| l == location)?;
        let mut values = Vec::new();
        for row in &p.before {
            values.extend_from_slice(row.values[j].numbers()?);
        }
        values.sort_unstable();
        values.dedup();
        (!values.is_empty() && values.len() <= MAX_ALTERNATIVES).then_some(values)
    }

    /// Like [Self::values_before] immediately after the instruction,
    /// including the unchanged values of skipped paths.
    pub fn values_after(&self, index: usize, location: &S::Location) -> Option<Vec<u32>> {
        let j = self.base.locations.iter().position(|l| l == location)?;
        Some(
            self.points.get(index)?.after.as_ref()?[j]
                .numbers()?
                .to_vec(),
        )
    }

    /// Distinct lists of memory operands on executing paths. Outer emptiness
    /// means there is no executing path. An empty inner list means an
    /// executing instruction with no memory accesses. None indicates a
    /// missing inventory or index. Unknown addresses remain explicit.
    /// [MAX_ALTERNATIVES] limits each incoming assignment separately.
    /// The combined inventory retains all their alternatives.
    pub fn memory_cases(&self, index: usize) -> Option<Vec<Vec<Operand<'_, S::Location>>>> {
        let point = self.points.get(index)?;
        let mut cases = Vec::new();
        for row in &point.before {
            let flags = row.key.flags;
            if point.executing & (1 << flags) == 0 {
                continue;
            }
            let resolve = |read: &dyn Fn(&S::Location) -> Option<u32>| {
                S::operands_with(self.base, index, |l| {
                    (self.flag_value)(flags, l).or_else(|| read(l))
                })
            };
            let operands =
                choices::cases(&self.base.locations, |j| row.values[j].numbers(), resolve)
                    .unwrap_or_else(|| {
                        vec![resolve(&|l| {
                            let j = self.base.locations.iter().position(|x| x == l)?;
                            row.values[j].value.constant
                        })]
                    });
            for candidate in operands {
                let list = candidate?;
                if !cases.contains(&list) {
                    cases.push(list);
                }
            }
        }
        Some(cases)
    }

    /// Apply the ordinary operand permissions to every executing alternative.
    /// Opaque exits, aliases, memory contents and devices require separate
    /// evidence, as for [RegisterAnalysis::verify_memory].
    pub fn verify_memory(&self, policy: &Policy<'_>) -> Result<(), Violation> {
        for index in 0..self.points.len() {
            let input = self
                .base
                .graph()
                .input_index(index)
                .expect("graph instruction");
            for list in self
                .memory_cases(index)
                .ok_or(Violation::Missing { input })?
            {
                policy.check_operands(input, &list, |_, _, _| Ok(()))?;
            }
        }
        Ok(())
    }
}

macro_rules! guarded {
    ($($profile:ty),+) => {$(
        impl RegisterAnalysis<$profile> {
            /// Refine register values, conditional transfers and memory
            /// operands by the incoming flags. Supply all register sources
            /// needed for constant folding. Flags are tracked automatically.
            pub fn guarded(&self) -> GuardedAnalysis<'_, $profile> {
                analyze(self)
            }
        }
    )+};
}

#[cfg(feature = "arm7tdmi")]
guarded!(arm7tdmi::Arm7TdmiArm);
#[cfg(feature = "arm946e-s")]
guarded!(arm946e_s::Arm946EsArm);
#[cfg(feature = "sh2")]
guarded!(sh2::Sh2);
#[cfg(feature = "sh4")]
guarded!(
    sh4::Sh4Pr0Sz0,
    sh4::Sh4Pr0Sz1,
    sh4::Sh4Pr1Sz0,
    sh4::Sh4Pr1Sz1
);
#[cfg(feature = "rp2a03")]
guarded!(rp2a03::Rp2A03);
#[cfg(feature = "w65c816")]
guarded!(
    w65c816::W65C816M8X8,
    w65c816::W65C816M8X16,
    w65c816::W65C816M16X8,
    w65c816::W65C816M16X16
);
