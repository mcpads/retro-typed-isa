//! Check non-stack stores over a closed call tree under one storage map.
//!
//! [Proof::verify_store_aliases] checks the separation promised by ordinary
//! store permissions, including writes in delay slots. [Proof::verify_words_untouched_mapped]
//! also rules out stores to a selected subset of the tracked words.
//!
//! The analysis assumes normal completion, correct entry contracts, a
//! stable map, valid access permissions and no interference. Store ranges
//! bound possible bytes, including gaps introduced by value joins. Neither
//! a concrete trace nor the values left in ordinary memory are certified.

use super::{
    Proof,
    limits::Boundary,
    storage::{PlacedStack, PlacementError, StackPlacement, StackTarget},
    word_writes::WriteError,
};
use crate::ByteSpan;
use std::collections::BTreeSet;

/// One possible non-stack write interval, including the final byte.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StoreSpan {
    /// Entry of the definition performing the store.
    pub entry: u32,
    /// Address of the writing instruction, including a delay slot.
    pub site: u32,
    /// Possible CPU bytes before mapping.
    pub bytes: ByteSpan,
    /// Exact tracked word permitted by [super::Permit::Word], if any.
    pub word: Option<u32>,
}

impl StoreSpan {
    fn merge(self, next: Self) -> Option<Self> {
        if (self.entry, self.site, self.word) != (next.entry, next.site, next.word)
            || !self.bytes.overlaps(next.bytes)
        {
            return None;
        }
        let first = self.bytes.first().min(next.bytes.first());
        let last = self.bytes.last().max(next.bytes.last());
        Some(Self {
            bytes: ByteSpan::indexed(0, first..=last, 1, 1)?,
            ..self
        })
    }
}

/// A successful check for a closed root.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedStores {
    /// Checked stack reservation under the same map.
    pub stack: PlacedStack,
    /// Non-stack writes ordered by entry, site and first byte. Overlapping
    /// observations of the same store are combined.
    pub stores: Vec<StoreSpan>,
}

/// A store range, the scope or its storage protection could not be established.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum AliasError {
    /// The root must be a verified definition.
    #[error("unknown definition {0:#010x}")]
    UnknownRoot(u32),
    /// An external body or callback may perform intermediate writes.
    #[error("unverified stores at {0:?}")]
    Open(Boundary),
    /// The stack budget, placement or fixed inventory failed.
    #[error(transparent)]
    Placement(#[from] PlacementError),
    /// A requested no-write contract failed.
    #[error(transparent)]
    Words(#[from] WriteError),
    /// No bound on the possible bytes was established.
    #[error("unresolved store at {site:#010x} in {entry:#010x}")]
    Unresolved {
        /// Entry of the definition.
        entry: u32,
        /// Writing instruction.
        site: u32,
    },
    /// The map omits a possible store byte.
    #[error("unmapped byte {address:#010x} of store at {site:#010x} in {entry:#010x}")]
    Unmapped {
        /// Entry of the definition.
        entry: u32,
        /// Writing instruction.
        site: u32,
        /// First unmapped CPU byte in this interval.
        address: u32,
    },
    /// A possible store byte conflicts with protected storage.
    #[error(
        "store at {site:#010x} in {entry:#010x} writes {address:#010x}, alias of {target:?} at {other:#010x}"
    )]
    Alias {
        /// Entry of the definition.
        entry: u32,
        /// Writing instruction.
        site: u32,
        /// CPU byte in the store interval.
        address: u32,
        /// CPU byte in the conflicting interval.
        other: u32,
        /// Inventory item, stack or additional protection.
        target: StackTarget,
    },
}

// A site can be visited under several incoming states. Retain every
// distinct interval and any unresolved observation, even on a later visit.
#[derive(Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Observation {
    entry: u32,
    site: u32,
    range: Option<(u32, u32)>,
    word: Option<u32>,
}

#[derive(Default, Debug)]
pub(super) struct Stores(BTreeSet<Observation>);

impl Stores {
    pub(super) fn record(
        &mut self,
        entry: u32,
        site: u32,
        bytes: Option<ByteSpan>,
        word: Option<u32>,
    ) {
        self.0.insert(Observation {
            entry,
            site,
            range: bytes.map(|b| (b.first(), b.last())),
            word,
        });
    }

    fn within(&self, entries: &BTreeSet<u32>) -> Result<Vec<StoreSpan>, AliasError> {
        let mut stores = Vec::<StoreSpan>::new();
        for &Observation {
            entry,
            site,
            range,
            word,
        } in &self.0
        {
            if !entries.contains(&entry) {
                continue;
            }
            let (first, last) = range.ok_or(AliasError::Unresolved { entry, site })?;
            let next = StoreSpan {
                entry,
                site,
                bytes: ByteSpan::indexed(0, first..=last, 1, 1).expect("ordered byte interval"),
                word,
            };
            if let Some(prev) = stores.last_mut()
                && let Some(merged) = prev.merge(next)
            {
                *prev = merged;
            } else {
                stores.push(next);
            }
        }
        Ok(stores)
    }
}

#[cfg(kani)]
#[kani::proof]
fn revisited_store_bytes() {
    // A merge preserves the union of the observations for every probe.
    // Overlap has a witness at one of the two starting bytes.
    let observation = || {
        let first: u32 = kani::any();
        let last: u32 = kani::any();
        kani::assume(first <= last);
        StoreSpan {
            entry: kani::any(),
            site: kani::any(),
            bytes: ByteSpan::indexed(0, first..=last, 1, 1).unwrap(),
            word: kani::any(),
        }
    };
    let a = observation();
    let b = observation();
    let covers = |s: StoreSpan, p| s.bytes.first() <= p && p <= s.bytes.last();
    let same = a.entry == b.entry && a.site == b.site && a.word == b.word;
    let shared = covers(a, b.bytes.first()) || covers(b, a.bytes.first());
    let result = a.merge(b);
    assert_eq!(result.is_some(), same && shared);
    if let Some(s) = result {
        let probe: u32 = kani::any();
        assert!(s.entry == a.entry && s.site == a.site && s.word == a.word);
        assert_eq!(covers(s, probe), covers(a, probe) || covers(b, probe));
    }
}

// Sorted, non-overlapping, inclusive code intervals.
fn conflicting_instruction(code: &[(ByteSpan, StackTarget)], first: u32, last: u32) -> Option<u32> {
    let i = code.partition_point(|(span, _)| span.last() < first);
    let start = code.get(i)?.0.first();
    (start <= last).then_some(start)
}

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(6)]
fn store_against_instructions() {
    // Independently enumerate each affected instruction byte.
    let pcs: [u32; 3] = kani::any();
    let width = if kani::any() { 2 } else { 4 };
    kani::assume(pcs[0] < pcs[1] && pcs[1] < pcs[2]);
    let code = pcs.map(|pc| {
        kani::assume(pc % width == 0);
        (
            ByteSpan::new(pc, width).unwrap(),
            StackTarget::Instruction(pc),
        )
    });
    let first: u32 = kani::any();
    let last: u32 = kani::any();
    kani::assume(first <= last);
    let count = kani::any::<usize>();
    kani::assume(count <= pcs.len());
    let expected = pcs[..count]
        .iter()
        .copied()
        .find(|pc| (0..width).any(|i| (first..=last).contains(&(pc + i))));
    assert_eq!(
        conflicting_instruction(&code[..count], first, last),
        expected
    );
}

impl Proof {
    // For reuse, reject even a granted store if its known CPU span
    // intersects code. Unknown pointers and mirrors still require the
    // consumer's disjointness proof. Layout starts with the instruction
    // intervals in increasing address order, followed by data.
    pub(super) fn check_code_stores<F, L>(&self) -> Result<(), super::Error<F, L>> {
        let fixed = &self.layout.fixed;
        let code =
            &fixed[..fixed.partition_point(|(_, t)| matches!(t, StackTarget::Instruction(_)))];
        for (first, last) in self.layout.stores.0.iter().filter_map(|store| store.range) {
            if let Some(pc) = conflicting_instruction(code, first, last) {
                return Err(super::Error::Inventory(pc));
            }
        }
        Ok(())
    }

    /// Check a closed root, including all concrete callees, against the
    /// complete fixed inventory, reserved stack and additional protection.
    /// Distinct ordinary stores may overlap each other or themselves.
    /// Only a tracked store may write its own word. Additional protection
    /// still applies to every byte of that word.
    ///
    /// This also works on proofs built without word tracking. Every store
    /// must have a bounded, fully mapped byte range. External calls and
    /// callbacks are rejected even if their final values are constrained.
    #[cfg_attr(feature = "psx-r3000a-core", doc = concat!(
        "\n# Return-slot store through a mirror\n\n```rust\n",
        include_str!("../../examples/checked_call_aliases.rs"), "\n```"
    ))]
    pub fn verify_store_aliases(
        &self,
        root: u32,
        limit: u32,
        placement: StackPlacement<'_>,
    ) -> Result<CheckedStores, AliasError> {
        let scope = self.reachable(root).ok_or(AliasError::UnknownRoot(root))?;
        let entries = self.closed_entries(scope).map_err(AliasError::Open)?;
        let report = self
            .verify_stack_limit(root, limit, &[])
            .map_err(PlacementError::from)?;
        let (stack, index) = self.place_stack(report, placement)?;
        let stores = self.layout.stores.within(&entries)?;
        index.check_stores(&stores)?;
        Ok(CheckedStores { stack, stores })
    }

    /// Check [Self::verify_store_aliases], then [Self::verify_words_untouched]
    /// on the same root. Requires a tracked-word inventory.
    pub fn verify_words_untouched_mapped(
        &self,
        root: u32,
        words: &[u32],
        limit: u32,
        placement: StackPlacement<'_>,
    ) -> Result<CheckedStores, AliasError> {
        let checked = self.verify_store_aliases(root, limit, placement)?;
        self.verify_words_untouched(root, words)?;
        Ok(checked)
    }
}
