//! Contracts on a finite set of writable words. These facts belong to
//! functions, not to ISA semantics or the initial bytes of a file.

use super::{
    Contract, Machine, Proof, RegisterValue, RegisterValues, arguments::Arguments, memory::Memory,
};
use std::collections::{BTreeMap, BTreeSet};

/// An exact source, relative to the entry of the containing definition.
/// Two distinct sources need not denote different bit patterns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin<L> {
    /// An exact word, including zero.
    Constant(u32),
    /// The value of this register at function entry.
    Register(L),
    /// The contents of this writable word at function entry.
    Word(u32),
    /// The contents immediately before the most recent invocation at
    /// the named site, after the calling slot. Observation only.
    Captured {
        /// Address of the linked instruction.
        site: u32,
        /// Address of the word returned by the callee.
        word: u32,
    },
}

impl<L> Origin<L> {
    pub(super) fn of(value: RegisterValue<L>, tag: Option<Self>) -> Option<Self> {
        match value {
            RegisterValue::Constant(n) => Some(Self::Constant(n)),
            RegisterValue::EntryOffset { base, offset: 0 } => Some(Self::Register(base)),
            RegisterValue::Unknown => tag,
            _ => None,
        }
    }
}

/// Additional guarantees on normal return. The default forgets all
/// writable words. Each output is relative to the same entry state.
#[derive(Clone, Copy, Debug)]
pub struct WordContract<'a, L> {
    /// Words retaining their exact incoming bit patterns.
    pub preserves: &'a [u32],
    /// Word addresses and their guaranteed contents. A register source
    /// must be an unconstrained ordinary GPR. Captures are local to a body.
    pub writes: &'a [(u32, Origin<L>)],
    /// Register outputs containing the old value of an incoming word.
    /// These must be distinct from ordinary register outputs.
    pub returns: &'a [(L, u32)],
}

impl<L> Default for WordContract<'_, L> {
    fn default() -> Self {
        Self {
            preserves: &[],
            writes: &[],
            returns: &[],
        }
    }
}

impl<L: Copy + Eq> WordContract<'_, L> {
    pub(super) fn valid<S: Machine<Location = L>>(
        &self,
        contract: &Contract<'_, L>,
        domain: &[L],
        words: &BTreeSet<u32>,
    ) -> bool {
        let reg = |r: &L| {
            domain.contains(r)
                && S::entry_base(r)
                && *r != S::SP
                && *r != S::LINK
                && S::initial(r).is_none()
        };
        let mut seen = BTreeSet::new();
        for &word in self.preserves {
            if !words.contains(&word) || !seen.insert(word) {
                return false;
            }
        }
        for &(word, value) in self.writes {
            if !words.contains(&word) || !seen.insert(word) {
                return false;
            }
            match value {
                Origin::Constant(_) => {}
                Origin::Word(w) if words.contains(&w) => {}
                Origin::Register(r)
                    if reg(&r) && !contract.requires.iter().any(|(l, _)| *l == r) => {}
                _ => return false,
            }
        }
        self.returns.iter().enumerate().all(|(i, (r, w))| {
            reg(r)
                && words.contains(w)
                && !contract.preserves.contains(r)
                && !contract.returns.iter().any(|(l, _)| l == r)
                && !self.returns[..i].iter().any(|(l, _)| l == r)
        })
    }
}

/// An explicit external assumption, conditional on the checked nonzero
/// guard. Every invocation must leave the calling routine, honor the
/// given ABI, and return normally without a pending result. Separately
/// checking other routines does not connect them to this open site.
/// No concrete destination or implementation is inferred.
#[derive(Clone, Copy, Debug)]
pub struct Callback<'a, L> {
    /// Address of the indirect linked owner.
    pub site: u32,
    /// Address of the writable word naming this callback.
    pub word: u32,
    /// Calling convention checked after the slot.
    pub contract: Contract<'a, L>,
    /// Only these writable words are assumed unchanged on return.
    pub preserves: &'a [u32],
}

/// Explicit authorization for a non-stack store in a word proof.
/// Both accepting cases require disjointness from code, literal pools
/// and protected stack words, including all physical aliases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permit {
    /// This access is not permitted.
    Reject,
    /// Require an ordinary whole-word store to this exact tracked address.
    Word(u32),
    /// Assert the store cannot affect any tracked word, even through
    /// an unresolved pointer. A known overlap is always rejected.
    Disjoint,
}

/// The state passed to a callee after its slot, before any callee effects.
#[derive(Clone, Debug)]
pub struct Inputs<L> {
    pub(super) values: RegisterValues<L>,
    pub(super) memory: Memory<L>,
    pub(super) arguments: Arguments<L>,
}

impl<L: Copy + Eq> Inputs<L> {
    /// Register facts including numeric ranges and entry-relative offsets.
    pub fn registers(&self) -> &RegisterValues<L> {
        &self.values
    }

    /// Exact origin of a register, if established on every incoming path.
    pub fn origin(&self, register: &L) -> Option<Origin<L>> {
        self.memory.origin(&self.values, *register)
    }

    /// Exact origin of a tracked word, absent on unknown or conflicting inputs.
    pub fn word(&self, address: u32) -> Option<Origin<L>> {
        self.memory.word(address)
    }
}

/// A whole-word store whose address is proved on every arrival.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WordStore<L> {
    /// Address of the tracked word.
    pub address: u32,
    /// Exact contents written, absent when unknown.
    pub source: Option<Origin<L>>,
}

/// A function proof and its verified word observations. Site keys are
/// instruction addresses in the supplied non-overlapping inventories.
#[derive(Debug)]
pub struct WordProof<L> {
    /// Known calls, open callback sites, assumptions and stack usage.
    pub graph: Proof,
    pub(super) observations: Observations<L>,
}

impl<L> WordProof<L> {
    /// Inputs to a concrete or guarded call, indexed by the owner.
    /// Register inputs remain available even with no tracked words.
    pub fn inputs(&self, site: u32) -> Option<&Inputs<L>> {
        self.observations.inputs.get(&site)
    }

    /// A tracked store indexed by the writing instruction, including slots.
    pub fn store(&self, pc: u32) -> Option<&WordStore<L>> {
        self.observations.stores.get(&pc)?.as_ref()
    }
}

#[derive(Debug)]
pub(super) struct Observations<L> {
    pub(super) inputs: BTreeMap<u32, Inputs<L>>,
    pub(super) stores: BTreeMap<u32, Option<WordStore<L>>>,
}

impl<L> Default for Observations<L> {
    fn default() -> Self {
        Self {
            inputs: BTreeMap::new(),
            stores: BTreeMap::new(),
        }
    }
}
