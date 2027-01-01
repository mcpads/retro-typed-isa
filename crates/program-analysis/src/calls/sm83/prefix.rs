//! Conventional register assignments for the SM83 scan policies.

use super::{GuardError, Proof};
use crate::{
    ByteSpan,
    routines::sm83::{Scan, WordStep},
};
use ::sm83::ByteRegister::{B, C, D, E};
use std::ops::Range;

impl Proof {
    /// Check a read-only scan with HL as cursor, B as remaining count,
    /// and C as prefix length. The valid bytes are a nonempty prefix of
    /// `first, first + 1, ...` followed only by `padding`. The values must
    /// fit in one byte and the padding cannot also be a prefix value.
    ///
    /// Check the setup, an indexed comparison against (HL), a padding loop
    /// starting at the first mismatch, and the final nonempty test.
    /// Conditional and unconditional edges may use JR or JP. Success falls
    /// through to the exclusive end with the length in C. All other inputs
    /// branch to `reject`. The caller provides a stable readable source,
    /// including two reads at the first mismatch, and checks both exits.
    /// Use [Scan::verify_prefix] for a different register assignment.
    pub fn verify_padded_prefix(
        &self,
        interval: Range<u16>,
        source: ByteSpan,
        first: u8,
        padding: u8,
        reject: u16,
    ) -> Result<(), GuardError> {
        Scan {
            source,
            remaining: B,
            length: C,
            reject,
        }
        .verify_prefix(self, interval, first, padding)
    }
}

/// Layout and exits for a counted little-endian word validator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaddedWords {
    /// Exact extent of the source in bytes, two bytes per slot.
    pub source: ByteSpan,
    /// The only value allowed at or beyond the used length.
    pub padding: u16,
    /// First instruction of the common cursor and counter advance.
    pub advance: u16,
    /// First instruction reached on any invalid word.
    pub reject: u16,
}

impl Proof {
    /// Verify a scan of 1..=255 words with the used count in C at entry.
    /// The caller proves C is within the word count, for instance with
    /// [Self::verify_padded_prefix] immediately before this interval.
    /// The source must be stable and disjoint from the stack.
    ///
    /// HL walks little-endian words, B counts remaining slots and D
    /// indexes the current slot. The low byte is copied to E, the high
    /// byte is saved across the index test. Use [Self::verify_word_routes]
    /// for both the used and padding arms. A valid array falls through to
    /// the exclusive end, an invalid word transfers to `scan.reject`.
    /// Use [Scan::verify_words] to choose the registers or both predicates.
    ///
    #[doc = concat!("```rust\n", include_str!("../../../examples/checked_sm83_words.rs"), "\n```")]
    pub fn verify_padded_words(
        &self,
        interval: Range<u16>,
        scan: PaddedWords,
        valid: impl Fn(u16) -> bool,
    ) -> Result<(), GuardError> {
        Scan {
            source: scan.source,
            remaining: B,
            length: C,
            reject: scan.reject,
        }
        .verify_words(
            self,
            interval,
            WordStep {
                index: D,
                low: E,
                advance: scan.advance,
            },
            valid,
            |word| word == scan.padding,
        )
    }
}
