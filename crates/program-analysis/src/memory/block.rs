//! Whole repeat instructions from concrete entry registers.
//!
//! A [Block] preserves per-step order separately from its byte sets.
//! [Block::verify_memory] checks every possible byte, including conditionally
//! reached search steps and temporary stack accesses. These are logical CPU
//! addresses. The caller establishes stable instruction bytes, uninterrupted
//! progress and any mapping to physical storage. No memory contents are assumed.
//! A loop-header join is insufficient to establish the initial register values.
//! [Block::verify_mapped_memory] checks a supplied storage map separately
//! from the ordering query [Block::first_mapped_dependency].

mod cursor;
#[cfg(any(feature = "z80-core", feature = "w65c816"))]
mod graph;
#[cfg(any(feature = "z80-core", feature = "w65c816"))]
pub use graph::{
    GuardedRepeatAnalysis, GuardedRepeatCertificate, GuardedRepeatState, RepeatAnalysis,
    RepeatCertificate, RepeatProfile, RepeatState,
};
mod inputs;
mod mapped;
pub use mapped::{MappedViolation, StorageDependency};
mod trace;

use super::{Policy, Reason};
use crate::ByteSpan;
use cursor::Cursor;
#[cfg(feature = "w65c816")]
pub use inputs::W65Entry;
#[cfg(feature = "z80-core")]
pub use inputs::Z80Entry;
use std::ops::RangeInclusive;
pub use trace::{Dependency, Event, Phase, Saved};
use typed_isa_core::AccessOccurrence;

/// An instruction with all required address and count inputs established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    limit: u32,
    source: Cursor,
    destination: Option<Cursor>,
    end: Exit,
}

/// Data phase of one zero-based iteration. Read precedes write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// Logical source address.
    pub read: u32,
    /// Logical destination address. Searches only read.
    pub write: Option<u32>,
    /// A search can stop before a later iteration.
    pub occurrence: AccessOccurrence,
}

/// Register results for one possible completion length. Flags and the
/// memory values read, copied or restored are outside this contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    /// Z80 address pairs and remaining byte count.
    Z80 {
        /// Updated source pointer.
        hl: u16,
        /// Updated destination, or the unchanged input for a search.
        de: Option<u16>,
        /// Zero on exhaustion. A match can leave bytes unexamined.
        bc: u16,
    },
    /// W65C816 registers after the last byte.
    W65c816 {
        /// Full accumulator.
        c: u16,
        /// Updated source index.
        x: u16,
        /// Updated destination index.
        y: u16,
        /// Destination bank.
        dbr: u8,
    },
    /// The HuC6280 restores its stack pointer even if a saved byte was overwritten.
    HuC6280 {
        /// Original stack pointer.
        sp: u8,
    },
}

/// First denied event on the longest possible path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("block event {event:?} denied ({reason})")]
pub struct Violation {
    /// Includes the direction, byte, occurrence and transfer phase.
    pub event: Event,
    /// The same failure as checking the byte individually.
    #[source]
    pub reason: Reason,
}

impl Block {
    /// Possible numbers of completed iterations. Only CPIR and CPDR
    /// can stop before the counter expires.
    pub fn lengths(self) -> RangeInclusive<u32> {
        let first = if self.destination.is_none() {
            1
        } else {
            self.limit
        };
        first..=self.limit
    }

    /// Read and optional write at a zero-based iteration, if reachable.
    pub fn step(self, index: u32) -> Option<Step> {
        (index < self.limit).then(|| Step {
            read: self.source.address(index),
            write: self.destination.map(|c| c.address(index)),
            occurrence: if index < *self.lengths().start() {
                AccessOccurrence::Always
            } else {
                AccessOccurrence::Conditional
            },
        })
    }

    /// Registers after a possible completion. An impossible count yields
    /// `None`, including a partial copy or an empty search.
    pub fn exit(self, completed: u32) -> Option<Exit> {
        if !self.lengths().contains(&completed) {
            return None;
        }
        if completed == self.limit {
            return Some(self.end);
        }
        let Exit::Z80 { de, .. } = self.end else {
            unreachable!("only searches end early")
        };
        Some(Exit::Z80 {
            hl: self.source.address(completed) as u16,
            de,
            bc: (self.limit - completed) as u16,
        })
    }

    /// All possible payload reads as sorted, disjoint intervals.
    /// Use [Self::events] for repetitions and temporary stack traffic.
    pub fn source_ranges(self) -> impl Iterator<Item = ByteSpan> {
        self.source.ranges(self.limit).into_iter().flatten()
    }

    /// All possible payload writes, excluding stack traffic.
    pub fn destination_ranges(self) -> impl Iterator<Item = ByteSpan> {
        self.destination
            .into_iter()
            .flat_map(move |c| c.ranges(self.limit))
            .flatten()
    }

    /// Whether the two payload byte sets intersect in logical memory.
    /// See [Self::first_dependency] for temporal ordering.
    pub fn overlaps(self) -> bool {
        self.source_ranges()
            .any(|a| self.destination_ranges().any(|b| a.overlaps(b)))
    }

    /// Apply [Policy::check] to each one-byte operation in execution order.
    /// The last possible read of a search also needs permission.
    pub fn verify_memory(self, policy: &Policy<'_>) -> Result<(), Violation> {
        for event in self.events() {
            policy
                .check(event.access)
                .map_err(|reason| Violation { event, reason })?;
        }
        Ok(())
    }
}

#[cfg(all(kani, feature = "z80-core", feature = "w65c816", feature = "huc6280"))]
mod proofs;
