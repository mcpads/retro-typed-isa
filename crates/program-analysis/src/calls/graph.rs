use super::{
    Call, Error, StackUsage,
    dependencies::{self, Dependencies, Failure},
};
use std::collections::{BTreeMap, BTreeSet};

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

/// Verified definitions, assumed entries and their direct dependencies.
#[derive(Debug)]
pub struct Proof {
    dependencies: Dependencies<u32>,
    callbacks: BTreeMap<u32, Vec<CallbackCall>>,
    pub(super) layout: super::storage::Layout,
    pub(super) tracked: Option<super::word_writes::Inventory>,
}

impl Proof {
    /// A definition's stack usage. External and unknown entries have none.
    pub fn stack(&self, entry: u32) -> Option<StackUsage> {
        self.dependencies.stack(entry)
    }

    /// All concrete calls in this definition, ordered by instruction address.
    /// A leaf has empty slices for both this and [Self::callbacks].
    /// External and unknown entries have no slice.
    pub fn calls(&self, entry: u32) -> Option<&[Call]> {
        self.dependencies.calls(entry)
    }

    /// All guarded callbacks in this definition, ordered by instruction address.
    pub fn callbacks(&self, entry: u32) -> Option<&[CallbackCall]> {
        self.callbacks.get(&entry).map(Vec::as_slice)
    }

    /// This definition and all its concrete transitive callees, once each in address
    /// order. External targets are included and have no [Self::calls].
    /// Returns `None` for an unknown or external starting address.
    pub fn reachable(&self, entry: u32) -> Option<impl Iterator<Item = u32>> {
        self.dependencies.reachable(entry)
    }

    /// All declared external addresses, including unused assumptions.
    /// See [Self::callbacks] for assumptions with no concrete address.
    pub fn assumptions(&self) -> impl Iterator<Item = u32> + '_ {
        self.dependencies.assumptions()
    }
}

pub(super) struct Local {
    concrete: dependencies::Local<u32>,
    callbacks: BTreeMap<u32, CallbackCall>,
}

impl Default for Local {
    fn default() -> Self {
        Self {
            concrete: dependencies::Local::new(),
            callbacks: BTreeMap::new(),
        }
    }
}

impl Local {
    pub(super) fn call(&mut self, edge: Call) {
        self.concrete.call(edge);
    }

    pub(super) fn callback(&mut self, edge: CallbackCall) {
        self.callbacks.entry(edge.site).or_insert(edge);
    }

    pub(super) fn observe(&mut self, depth: u32) {
        self.concrete.observe(depth);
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

    pub(super) fn finish<F, L>(self, layout: super::storage::Layout) -> Result<Proof, Error<F, L>> {
        let mut callbacks = BTreeMap::new();
        let mut bodies = BTreeMap::new();
        for (entry, mut body) in self.bodies {
            body.concrete.open = !body.callbacks.is_empty();
            callbacks.insert(entry, body.callbacks.into_values().collect());
            bodies.insert(entry, body.concrete);
        }
        let dependencies =
            Dependencies::finish(bodies, self.external).map_err(|error| match error {
                Failure::Recursion => Error::Recursion,
                Failure::Overflow(entry) => Error::Overflow(entry),
            })?;
        Ok(Proof {
            dependencies,
            callbacks,
            layout,
            tracked: None,
        })
    }
}
