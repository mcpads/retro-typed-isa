//! Pre-call stack data at the same boundary as register inputs.

use super::{Inputs, Origin, RegisterValue};
use crate::KnownBits;

/// One four-byte data argument immediately after the calling slot.
/// A known value need not have a single source, for example a range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StackWord<L> {
    /// A register-sized value valid on every arrival.
    pub value: RegisterValue<L>,
    /// Bits held in common even if the numeric interval widened.
    pub bits: KnownBits,
    /// An exact identity relative to the caller's entry, when proved.
    pub origin: Option<Origin<L>>,
}

#[derive(Debug, Clone)]
pub(super) struct Arguments<L> {
    bytes: u32,
    // Only known, live words. A large declared area need not be populated.
    words: Vec<(u32, StackWord<L>)>,
}

impl<L> Arguments<L> {
    pub(super) fn new(bytes: u32, words: impl Iterator<Item = (u32, StackWord<L>)>) -> Self {
        Self {
            bytes,
            words: words.collect(),
        }
    }
}

fn covers(bytes: u32, offset: u32) -> bool {
    offset.is_multiple_of(4) && offset.checked_add(4).is_some_and(|end| end <= bytes)
}

impl<L: Copy> Inputs<L> {
    /// Writable argument bytes declared by the callee, starting at its entry SP.
    pub fn stack_arguments(&self) -> u32 {
        self.arguments.bytes
    }

    /// Query an aligned byte offset from the post-slot SP. Outside the
    /// declared argument area, or at an unaligned offset, return `None`.
    /// An in-bounds word without evidence has [RegisterValue::Unknown]
    /// and no origin. These facts do not survive the call.
    pub fn stack_word(&self, offset: u32) -> Option<StackWord<L>> {
        if !covers(self.arguments.bytes, offset) {
            return None;
        }
        let words = &self.arguments.words;
        Some(match words.binary_search_by_key(&offset, |(at, _)| *at) {
            Ok(i) => words[i].1,
            Err(_) => StackWord {
                value: RegisterValue::Unknown,
                bits: KnownBits::UNKNOWN,
                origin: None,
            },
        })
    }
}

#[cfg(kani)]
#[kani::proof]
fn complete_argument() {
    let bytes: u32 = kani::any();
    let off: u32 = kani::any();
    let last = u64::from(off) + 3;
    assert_eq!(covers(bytes, off), off & 3 == 0 && last < u64::from(bytes));
}
