use super::Error;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// One checked call with a concrete target. Depth is measured after the call slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Call {
    /// Address of the linked instruction.
    pub site: u32,
    /// Declared callee entry.
    pub target: u32,
    /// Live caller frame bytes at this particular call.
    pub depth: u32,
}

/// A guarded invocation whose possible implementations remain external.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CallbackCall {
    /// Address of the linked instruction.
    pub site: u32,
    /// Address of the writable word, never a proposed callee address.
    pub word: u32,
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

/// Verified definitions, assumed entries and their direct dependencies.
#[derive(Debug)]
pub struct Proof {
    stacks: BTreeMap<u32, StackUsage>,
    calls: BTreeMap<u32, Vec<Call>>,
    callbacks: BTreeMap<u32, Vec<CallbackCall>>,
    external: BTreeSet<u32>,
    pub(super) layout: super::storage::Layout,
    pub(super) tracked: Option<super::word_writes::Inventory>,
}

impl Proof {
    /// A definition's stack usage. External and unknown entries have none.
    pub fn stack(&self, entry: u32) -> Option<StackUsage> {
        self.stacks.get(&entry).copied()
    }

    /// All concrete calls in this definition, ordered by instruction address.
    /// A leaf has empty slices for both this and [Self::callbacks].
    /// External and unknown entries have no slice.
    pub fn calls(&self, entry: u32) -> Option<&[Call]> {
        self.calls.get(&entry).map(Vec::as_slice)
    }

    /// All guarded callbacks in this definition, ordered by instruction address.
    pub fn callbacks(&self, entry: u32) -> Option<&[CallbackCall]> {
        self.callbacks.get(&entry).map(Vec::as_slice)
    }

    /// This definition and all its concrete transitive callees, once each in address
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

    /// All declared external addresses, including unused assumptions.
    /// See [Self::callbacks] for assumptions with no concrete address.
    pub fn assumptions(&self) -> impl Iterator<Item = u32> + '_ {
        self.external.iter().copied()
    }
}

#[derive(Default)]
pub(super) struct Local {
    peak: u32,
    calls: BTreeMap<u32, Call>,
    callbacks: BTreeMap<u32, CallbackCall>,
}

impl Local {
    pub(super) fn call(&mut self, edge: Call) {
        self.calls.entry(edge.site).or_insert(edge);
    }

    pub(super) fn callback(&mut self, edge: CallbackCall) {
        self.callbacks.entry(edge.site).or_insert(edge);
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
    pub(super) fn finish<F, L>(self, layout: super::storage::Layout) -> Result<Proof, Error<F, L>> {
        let mut callers = BTreeMap::<_, Vec<_>>::new();
        let mut remaining = BTreeMap::new();
        let mut ready = VecDeque::new();
        let mut stacks = BTreeMap::new();
        let mut calls = BTreeMap::new();
        let mut callbacks = BTreeMap::new();
        for (entry, body) in self.bodies {
            let mut usage = StackUsage {
                local: body.peak,
                checked: body.peak,
                open: !body.callbacks.is_empty(),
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
            callbacks.insert(entry, body.callbacks.into_values().collect());
        }
        while let Some(leaf) = ready.pop_front() {
            let child = stacks[&leaf];
            for (parent, depth) in callers.remove(&leaf).unwrap_or_default() {
                let stack = stacks.get_mut(&parent).unwrap();
                stack.include(depth, child).ok_or(Error::Overflow(parent))?;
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
            callbacks,
            external: self.external,
            layout,
            tracked: None,
        })
    }
}

#[cfg(kani)]
mod proofs;
