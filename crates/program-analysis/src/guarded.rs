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
    ByteSpan, MAX_ALTERNATIVES, RegisterAnalysis, Tracked, Value, choices,
    memory::{MemoryProfile, Operand, Policy, Violation},
};
use std::{collections::VecDeque, hash::Hash};
use typed_isa_core::{DirectControlKind, LocatedPoint};

#[cfg(feature = "arm7tdmi")]
mod arm;
mod certificate;
mod edge;
use edge::Edge;
mod scratch;
pub use scratch::ScratchError;
#[cfg(feature = "m68000")]
mod m68000;
#[cfg(any(
    feature = "allegrex",
    feature = "psx-r3000a",
    feature = "vr4300",
    feature = "r5900"
))]
mod mips;
#[cfg(feature = "powerpc-gekko-750cl")]
mod powerpc;
#[cfg(feature = "sm83")]
mod sm83;
#[cfg(any(
    feature = "powerpc-gekko-750cl",
    feature = "huc6280",
    feature = "rp2a03",
    feature = "w65c816",
    feature = "sh2",
    feature = "sh4",
    feature = "z80",
    feature = "sm83",
    feature = "m68000"
))]
mod status;
pub use certificate::{GuardedCertificate, GuardedState};
mod transfer;
#[cfg(feature = "z80")]
mod z80;

#[cfg(kani)]
mod proofs;

mod guard;
pub(crate) use guard::Guard;

/// Profiles admitting condition-sensitive register and memory analysis.
/// The contract is sealed to the supported implementations.
pub trait GuardedProfile: Guard {}
impl<S: Guard> GuardedProfile for S {}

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
    // Registers whose delayed result can mature after this read. A new
    // edge can change this set without changing the visible numbers.
    settling: Vec<usize>,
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
        delay: Option<usize>,
        work: &mut VecDeque<(usize, usize)>,
    ) {
        if let Some((j, row)) = self
            .before
            .iter_mut()
            .enumerate()
            .find(|(_, r)| r.key == key)
        {
            let mut changed = join(&mut row.values, values);
            if let Some(j) = delay
                && !row.settling.contains(&j)
            {
                row.settling.push(j);
                changed = true;
            }
            if changed && !row.queued {
                work.push_back((index, j));
                row.queued = true;
            }
        } else {
            self.flags |= 1 << key.flags;
            work.push_back((index, self.before.len()));
            self.before.push(Arrival {
                key,
                values: values.to_vec(),
                settling: delay.into_iter().collect(),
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

fn admits_entry<S: Guard>(base: &RegisterAnalysis<S>, flags: u8) -> bool {
    base.locations.iter().zip(&base.entry).all(|(l, n)| {
        n.zip(S::flag_value(flags, l))
            .is_none_or(|(seed, bit)| seed == bit)
    })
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
        // Only independent entry bindings restrict the initial key.
        // A backedge may later arrive with a different assignment.
        if !admits_entry(base, flags) {
            continue;
        }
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
            None,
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
        let conditional = owner.is_none()
            && (S::register_branch(ins)
                || (flow.fallthrough.is_some()
                    && matches!(target, Some((_, DirectControlKind::Transfer)))));
        let delayed = base
            .delayed_write(index)
            .and_then(|l| base.locations.iter().position(|x| x == l));
        let execute = S::executes(ins, flags);
        let outcomes = transfer::step(base, index, row, execute, conditional);
        if execute {
            points[index].executing |= 1 << flags;
        }

        for (mut output, route) in outcomes {
            let taken = route.taken;
            if let Some(direction) = taken {
                points[index].branches[usize::from(direction)] = true;
            } else if conditional {
                // An unknown counter or predicate cannot justify pruning.
                points[index].branches = [true; 2];
            }
            for next in assignments(route.flags) {
                // Tracked status bits are views of the destination assignment.
                // Update them together, after every producer read the old state.
                for (value, location) in output.iter_mut().zip(&base.locations) {
                    if let Some(bit) = S::flag_value(next, location) {
                        *value = tracked(Some(bit));
                    }
                }
                points[index].record_output(&output);
                for &dest in graph.successors(index).expect("graph instruction") {
                    let edge = Edge::new(
                        flow.delay_slot.as_ref().map(|s| s.execution),
                        owner.is_some(),
                        graph.slot_owner(dest) == Some(index),
                        matches!(target, Some((_, DirectControlKind::LinkedTransfer))),
                    );
                    if let Some(successor) = key.successor(
                        next,
                        taken,
                        edge,
                        target.map(|(point, _)| point),
                        flow.fallthrough.as_ref(),
                        &items[dest].point,
                    ) {
                        // The only admitted consecutive delayed writes to
                        // one GPR forward the first unknown merge result.
                        let mut forwarded;
                        let visible = if let Some(j) = delayed
                            && base.delayed_write(dest) == Some(&base.locations[j])
                        {
                            forwarded = output.clone();
                            forwarded[j] = tracked(None);
                            &forwarded
                        } else {
                            &output
                        };
                        points[dest].arrive(dest, successor, visible, delayed, &mut work);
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

pub(crate) fn assignments(mut set: u16) -> impl Iterator<Item = u8> {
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
    /// ARM, Thumb, MC68000, MOS and HuC6280 use bit `8*N + 4*Z + 2*C + V`. SuperH uses
    /// bit `T`. Z80 uses S and P/V in place of N and V. SM83 uses
    /// only Z and C in the same positions. MIPS profiles use bit zero
    /// for the single integer state, with no implied coprocessor flags.
    /// Gekko and 750CL use CR0 in LT, GT, EQ, SO order (weights 8, 4, 2, 1).
    /// Track other PowerPC condition bits explicitly with `ConditionBit`.
    /// An unreachable instruction has zero bits. An invalid index has none.
    pub fn flags_before(&self, index: usize) -> Option<u16> {
        Some(self.points.get(index)?.flags)
    }

    /// Whether the instruction executes on every arrival or is always
    /// skipped. Mixed, unreachable and invalid cases return None.
    /// On SM83 and Z80 a skipped conditional CALL or RET has no stack
    /// effect. Thumb conditional branches execute on both outcomes. Query
    /// [Self::branch_taken] for the direction.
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
        self.verify_memory_with(policy, |_, _, _| Ok(()))
    }

    pub(crate) fn verify_memory_with<E: From<Violation>>(
        &self,
        policy: &Policy<'_>,
        mut check_write: impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<(), E> {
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
                policy.check_operands(input, &list, &mut check_write)?;
            }
        }
        Ok(())
    }
}

impl<S: GuardedProfile> RegisterAnalysis<S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Refine register values, conditional transfers and memory operands
    /// by the incoming flags. Supply all register sources needed for
    /// constant folding. Flags are tracked automatically.
    pub fn guarded(&self) -> GuardedAnalysis<'_, S> {
        analyze(self)
    }
}
