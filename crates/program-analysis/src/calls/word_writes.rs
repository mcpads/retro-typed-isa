//! Check tracked **stores** throughout the concrete callees of one entry.
//!
//! [WordContract::preserves](super::WordContract::preserves) constrains the
//! value on return. A store followed by a restore still has two writing
//! sites. This query counts each structural site once, including slots,
//! regardless of the value stored or the number of callers.
//!
//! Only proofs built with a tracked-word inventory support this query.
//! It assumes the original store grants, disjoint stack and stable mapping.
//! Callers establish [super::Permit::Disjoint] through all physical aliases.
//! The inventory excludes unrelated storage and asynchronous writers.
use super::{Observations, Proof, limits::Boundary};
use std::collections::{BTreeMap, BTreeSet};

/// One tracked store in the verified inventory. Ordered by entry, then
/// instruction address, then the address of the affected word.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct WordWrite {
    /// Address of the definition containing the instruction.
    pub entry: u32,
    /// Address of the writing instruction, including a delay slot.
    pub site: u32,
    /// First byte of a tracked four-byte word.
    pub address: u32,
}

/// A requested scope or a supplied word-write contract cannot be established.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum WriteError {
    /// Only a verified definition can serve as the root.
    #[error("unknown definition {0:#010x}")]
    UnknownRoot(u32),
    /// The function set was checked without word tracking.
    #[error("word tracking was not enabled")]
    NoTracking,
    /// Final register and word guarantees cannot exclude intermediate writes.
    #[error("unverified writes at {0:?}")]
    Open(Boundary),
    /// The proposal omits a reachable site.
    #[error("missing store {0:?}")]
    Missing(WordWrite),
    /// The proposal contains a different or unreachable site.
    #[error("unexpected store {0:?}")]
    Unexpected(WordWrite),
    /// One site appears twice in a proposal.
    #[error("duplicate store {0:?}")]
    Duplicate(WordWrite),
    /// The word was absent from the inventory when the proof was built.
    #[error("untracked word {0:#010x}")]
    Untracked(u32),
    /// A no-write request names one word twice.
    #[error("duplicate word {0:#010x}")]
    DuplicateWord(u32),
    /// An instruction can write a protected word.
    #[error("possible store {0:?}")]
    Written(WordWrite),
}

#[derive(Debug)]
pub(super) struct Inventory {
    words: BTreeSet<u32>,
    stores: BTreeSet<WordWrite>,
}

impl Inventory {
    pub(super) fn new<L>(
        words: BTreeSet<u32>,
        owners: &BTreeMap<u32, u32>,
        log: &Observations<L>,
    ) -> Self {
        let stores = log
            .stores
            .iter()
            .filter_map(|(&site, store)| {
                Some(WordWrite {
                    entry: owners[&site],
                    site,
                    address: store.as_ref()?.address,
                })
            })
            .collect();
        Self { words, stores }
    }
}

impl Proof {
    fn closed_words(&self, root: u32) -> Result<(&Inventory, BTreeSet<u32>), WriteError> {
        let scope = self.reachable(root).ok_or(WriteError::UnknownRoot(root))?;
        let inventory = self.tracked.as_ref().ok_or(WriteError::NoTracking)?;
        Ok((
            inventory,
            self.closed_entries(scope).map_err(WriteError::Open)?,
        ))
    }

    pub(super) fn closed_entries(
        &self,
        scope: impl Iterator<Item = u32>,
    ) -> Result<BTreeSet<u32>, Boundary> {
        let mut entries = BTreeSet::new();
        for caller in scope {
            let Some(callbacks) = self.callbacks(caller) else {
                return Err(Boundary::External(caller));
            };
            if let Some(c) = callbacks.first() {
                return Err(Boundary::Callback {
                    caller,
                    site: c.site,
                    word: c.word,
                });
            }
            entries.insert(caller);
        }
        Ok(entries)
    }

    /// All tracked stores reachable through concrete calls, sorted and
    /// deduplicated. A reachable external function or callback fails even
    /// if the assumed implementation promises to restore every word.
    pub fn word_writes(&self, root: u32) -> Result<Vec<WordWrite>, WriteError> {
        let (inventory, entries) = self.closed_words(root)?;
        Ok(inventory
            .stores
            .iter()
            .filter(|s| entries.contains(&s.entry))
            .copied()
            .collect())
    }

    /// Require the complete set of tracked stores. Each triple must
    /// correspond to the original body, site and address exactly once.
    /// The order of the proposal is irrelevant.
    pub fn verify_word_writes(&self, root: u32, proposal: &[WordWrite]) -> Result<(), WriteError> {
        let (inventory, entries) = self.closed_words(root)?;
        let mut seen = BTreeSet::new();
        for &site in proposal {
            if !seen.insert(site) {
                return Err(WriteError::Duplicate(site));
            }
        }
        for &site in proposal {
            if !entries.contains(&site.entry) || !inventory.stores.contains(&site) {
                return Err(WriteError::Unexpected(site));
            }
        }
        if let Some(&missing) = inventory
            .stores
            .difference(&seen)
            .find(|s| entries.contains(&s.entry))
        {
            return Err(WriteError::Missing(missing));
        }
        Ok(())
    }

    /// Check that none of the named tracked words is written by this
    /// definition or its transitive callees. Reject duplicates and addresses
    /// absent from the original inventory. Reads are allowed.
    #[cfg_attr(feature = "psx-r3000a-core", doc = concat!(
        "\n# Restore in a PSX return slot\n\n```rust\n",
        include_str!("../../examples/checked_word_writes.rs"), "\n```"
    ))]
    pub fn verify_words_untouched(&self, root: u32, words: &[u32]) -> Result<(), WriteError> {
        let (inventory, entries) = self.closed_words(root)?;
        let mut protected = BTreeSet::new();
        for &address in words {
            if !inventory.words.contains(&address) {
                return Err(WriteError::Untracked(address));
            }
            if !protected.insert(address) {
                return Err(WriteError::DuplicateWord(address));
            }
        }
        if let Some(&site) = inventory
            .stores
            .iter()
            .find(|s| entries.contains(&s.entry) && protected.contains(&s.address))
        {
            return Err(WriteError::Written(site));
        }
        Ok(())
    }
}
