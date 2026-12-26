//! Resolve and compare bytes relative to the same register value.
//!
//! A signed 16-bit displacement and at most 255 bytes cannot span a full
//! 32- or 64-bit address space. Comparing relative offsets before wrapping
//! therefore also handles accesses across zero.

use crate::StorageRelation;
use std::ops::Range;

/// Address selection in increasing memory address order. Profiles map
/// endian-dependent instruction names to the appropriate selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ByteSelection {
    /// The full width starting at the effective address.
    Contiguous,
    /// The full naturally aligned block containing the effective address.
    Aligned,
    /// From the start of the block through the addressed element, inclusive.
    Through {
        /// Size of one element, in bytes.
        element_bytes: u8,
    },
    /// From the addressed element, inclusive, to the end of the block.
    From {
        /// Size of one element, in bytes.
        element_bytes: u8,
    },
}

/// A byte interval relative to a base in a 32- or 64-bit address space.
/// This is an arithmetic helper. The profile owns the base register and
/// decides whether two accesses use the same value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelativeBytes {
    /// Signed displacement before byte selection.
    pub displacement: i16,
    /// Full operand or containing block size, in bytes.
    pub width: u8,
    /// Part of the operand to transfer.
    pub selection: ByteSelection,
}

impl RelativeBytes {
    /// Half-open offsets relative to the base register. Only its low byte
    /// is needed. An aligned block must have a power-of-two size and a
    /// whole number of nonempty elements.
    pub fn offsets(self, base_low: u8) -> Option<Range<i32>> {
        let d = i32::from(self.displacement);
        let width = i32::from(self.width);
        if self.selection == ByteSelection::Contiguous {
            return (width != 0).then_some(d..d + width);
        }
        if !self.width.is_power_of_two() {
            return None;
        }
        let lane = (i32::from(base_low) + d).rem_euclid(width);
        let start = d - lane;
        let end = start + width;
        let element = match self.selection {
            ByteSelection::Through { element_bytes } | ByteSelection::From { element_bytes } => {
                i32::from(element_bytes)
            }
            _ => return Some(start..end),
        };
        if element == 0 || width % element != 0 {
            return None;
        }
        let first = start + lane / element * element;
        Some(if matches!(self.selection, ByteSelection::Through { .. }) {
            start..first + element
        } else {
            first..end
        })
    }

    /// Compare two accesses with the same base. Given no low byte, require
    /// the same relation at every residue modulo the largest aligned block.
    pub fn relation(self, other: Self, base_low: Option<u8>) -> StorageRelation {
        use StorageRelation::*;
        let compare = |low| {
            let (Some(a), Some(b)) = (self.offsets(low), other.offsets(low)) else {
                return Unknown;
            };
            if a == b {
                Same
            } else if a.start < b.end && b.start < a.end {
                Overlapping
            } else {
                Disjoint
            }
        };
        if let Some(low) = base_low {
            return compare(low);
        }
        let period = |x: Self| match x.selection {
            ByteSelection::Contiguous => 1,
            _ => x.width,
        };
        let first = compare(0);
        if (1..period(self).max(period(other))).all(|low| compare(low) == first) {
            first
        } else {
            Unknown
        }
    }
}
