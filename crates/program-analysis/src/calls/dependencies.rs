//! Concrete dependencies and bottom-up costs, independent of the PC width.
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// One checked call with a concrete target. Depth is measured after the call slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Call<A> {
    /// Address of the linked instruction.
    pub site: A,
    /// Declared callee entry.
    pub target: A,
    /// Live caller frame bytes at this particular call.
    pub depth: u32,
}

/// Stack costs in bytes, excluding the incoming argument area.
#[derive(Debug, Default, Clone, Copy, Eq, PartialEq)]
pub struct StackUsage {
    local: u32,
    checked: u32,
    open: bool,
}

impl StackUsage {
    // Both facts describe the same set of paths. Reaching any external
    // implementation prevents claiming a closed bound for the caller.
    fn include(&mut self, depth: u32, child: Self) -> Option<()> {
        let nested = depth.checked_add(child.checked)?;
        self.checked = self.checked.max(nested);
        self.open |= child.open;
        Some(())
    }

    /// Maximum space allocated by this body alone.
    pub fn local(&self) -> u32 {
        self.local
    }

    /// Maximum over the checked part of all call chains. Stops at
    /// external entries. Use [Self::bound] to require a closed bound.
    pub fn checked(&self) -> u32 {
        self.checked
    }

    /// Upper bound including nested frames, absent if this function
    /// depends (even indirectly) on any external implementation.
    pub fn bound(&self) -> Option<u32> {
        (!self.open).then_some(self.checked)
    }
}

/// Verified definitions, explicit assumptions and their direct dependencies.
#[derive(Debug)]
pub struct Dependencies<A> {
    pub(super) installed: super::installation::Inventory<A>,
    stacks: BTreeMap<A, StackUsage>,
    calls: BTreeMap<A, Vec<Call<A>>>,
    external: BTreeSet<A>,
}

impl<A: Ord + Copy> Dependencies<A> {
    /// A definition's stack usage. External and unknown entries have none.
    pub fn stack(&self, entry: A) -> Option<StackUsage> {
        self.stacks.get(&entry).copied()
    }

    /// All concrete calls in this definition, ordered by instruction address.
    /// A leaf has an empty slice.
    /// External and unknown entries have no slice.
    pub fn calls(&self, entry: A) -> Option<&[Call<A>]> {
        self.calls.get(&entry).map(Vec::as_slice)
    }

    /// This definition and all its concrete transitive callees, once each in address
    /// order. External targets are included and have no [Self::calls].
    /// Returns `None` for an unknown or external starting address.
    pub fn reachable(&self, entry: A) -> Option<impl Iterator<Item = A>> {
        self.calls(entry)?;
        let mut pending = vec![entry];
        let mut seen = BTreeSet::new();
        while let Some(at) = pending.pop() {
            if seen.insert(at)
                && let Some(edges) = self.calls(at)
            {
                pending.extend(edges.iter().map(|edge| edge.target));
            }
        }
        Some(seen.into_iter())
    }

    /// All declared external addresses, including unused assumptions.
    pub fn assumptions(&self) -> impl Iterator<Item = A> + '_ {
        self.external.iter().copied()
    }
}

pub(super) enum Failure<A> {
    Overflow(A),
    Recursion,
}

pub(super) struct Local<A> {
    peak: u32,
    calls: BTreeMap<A, Call<A>>,
    pub(super) open: bool,
}

impl<A: Ord + Copy> Local<A> {
    pub(super) fn new() -> Self {
        Self {
            peak: 0,
            calls: BTreeMap::new(),
            open: false,
        }
    }
    pub(super) fn call(&mut self, edge: Call<A>) {
        self.calls.entry(edge.site).or_insert(edge);
    }
    pub(super) fn observe(&mut self, depth: u32) {
        self.peak = self.peak.max(depth);
    }
}

impl<A: Ord + Copy> Dependencies<A> {
    // Process leaves first without recursion on the host stack. Count
    // sites, not distinct callees. Two calls can have different depths.
    pub(super) fn finish(
        bodies: BTreeMap<A, Local<A>>,
        external: BTreeSet<A>,
        installed: super::installation::Inventory<A>,
    ) -> Result<Self, Failure<A>> {
        let mut callers = BTreeMap::<_, Vec<_>>::new();
        let mut remaining = BTreeMap::new();
        let mut ready = VecDeque::new();
        let mut stacks = BTreeMap::new();
        let mut calls = BTreeMap::new();
        for (entry, body) in bodies {
            let mut usage = StackUsage {
                local: body.peak,
                checked: body.peak,
                open: body.open,
            };
            let mut count = 0usize;
            for edge in body.calls.values() {
                if external.contains(&edge.target) {
                    usage.open = true;
                } else {
                    callers
                        .entry(edge.target)
                        .or_default()
                        .push((entry, edge.depth));
                    count += 1;
                }
            }
            if count == 0 {
                ready.push_back(entry);
            }
            remaining.insert(entry, count);
            stacks.insert(entry, usage);
            calls.insert(entry, body.calls.into_values().collect());
        }
        while let Some(leaf) = ready.pop_front() {
            let child = stacks[&leaf];
            for (parent, depth) in callers.remove(&leaf).unwrap_or_default() {
                let stack = stacks.get_mut(&parent).unwrap();
                stack
                    .include(depth, child)
                    .ok_or(Failure::Overflow(parent))?;
                let pending = remaining.get_mut(&parent).unwrap();
                *pending -= 1;
                if *pending == 0 {
                    ready.push_back(parent);
                }
            }
        }
        if remaining.values().any(|n| *n != 0) {
            return Err(Failure::Recursion);
        }
        Ok(Self {
            installed,
            stacks,
            calls,
            external,
        })
    }
}

#[cfg(kani)]
mod proofs;
