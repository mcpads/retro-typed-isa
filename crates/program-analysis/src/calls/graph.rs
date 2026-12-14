use super::Error;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// One checked call. Depth is measured after the call slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Call {
    /// Address of the linked instruction.
    pub site: u32,
    /// Declared callee entry.
    pub target: u32,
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

/// Verified definitions, assumed entries and their direct dependencies.
#[derive(Debug)]
pub struct Proof {
    stacks: BTreeMap<u32, StackUsage>,
    calls: BTreeMap<u32, Vec<Call>>,
    external: BTreeSet<u32>,
}

impl Proof {
    /// A definition's stack usage. External and unknown entries have none.
    pub fn stack(&self, entry: u32) -> Option<StackUsage> {
        self.stacks.get(&entry).copied()
    }

    /// All calls in this definition, ordered by instruction address.
    /// An empty slice denotes a checked leaf. An absent slice is not a leaf.
    pub fn calls(&self, entry: u32) -> Option<&[Call]> {
        self.calls.get(&entry).map(Vec::as_slice)
    }

    /// This definition and all its transitive callees, once each in address
    /// order. External targets are included and have no [Self::calls].
    /// Returns `None` for an unknown or external starting address.
    pub fn reachable(&self, entry: u32) -> Option<impl Iterator<Item = u32>> {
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

    /// All declared external entries, including unused assumptions.
    pub fn assumptions(&self) -> impl Iterator<Item = u32> + '_ {
        self.external.iter().copied()
    }
}

#[derive(Default)]
pub(super) struct Local {
    peak: u32,
    calls: BTreeMap<u32, Call>,
}

impl Local {
    pub(super) fn call(&mut self, edge: Call) {
        self.calls.entry(edge.site).or_insert(edge);
    }

    pub(super) fn observe(&mut self, depth: u32) {
        self.peak = self.peak.max(depth);
    }
}

#[derive(Default)]
pub(super) struct Graph {
    bodies: BTreeMap<u32, Local>,
    external: BTreeSet<u32>,
}

impl Graph {
    pub(super) fn add(&mut self, entry: u32, local: Local) {
        self.bodies.insert(entry, local);
    }

    pub(super) fn assume(&mut self, entry: u32) {
        self.external.insert(entry);
    }

    // Process leaves first without recursion on the host stack. Count
    // sites, not distinct callees. Two calls can have different depths.
    pub(super) fn finish<F, L>(self) -> Result<Proof, Error<F, L>> {
        let mut callers = BTreeMap::<_, Vec<_>>::new();
        let mut remaining = BTreeMap::new();
        let mut ready = VecDeque::new();
        let mut stacks = BTreeMap::new();
        let mut calls = BTreeMap::new();
        for (entry, body) in self.bodies {
            let mut usage = StackUsage {
                local: body.peak,
                checked: body.peak,
                open: false,
            };
            let mut count = 0usize;
            for edge in body.calls.values() {
                if self.external.contains(&edge.target) {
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
                let nested = depth
                    .checked_add(child.checked)
                    .ok_or(Error::Overflow(parent))?;
                stack.checked = stack.checked.max(nested);
                stack.open |= child.open;
                let pending = remaining.get_mut(&parent).unwrap();
                *pending -= 1;
                if *pending == 0 {
                    ready.push_back(parent);
                }
            }
        }
        if remaining.values().any(|n| *n != 0) {
            return Err(Error::Recursion);
        }
        Ok(Proof {
            stacks,
            calls,
            external: self.external,
        })
    }
}
