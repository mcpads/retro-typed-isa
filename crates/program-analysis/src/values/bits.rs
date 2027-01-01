//! A fact is a pair of disjoint sets of definitely zero and one bits.
//! Joins keep only facts that hold on every arrival.
use super::RegisterValue;

/// Known bits of a register's 32-bit numeric view. No facts about other
/// register views, possible correlations or the source of a value follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KnownBits {
    ones: u32,
    zeros: u32,
}

impl KnownBits {
    /// Neither value of any bit has been ruled out.
    pub const UNKNOWN: Self = Self { ones: 0, zeros: 0 };

    /// Every bit is known.
    pub const fn constant(value: u32) -> Self {
        Self {
            ones: value,
            zeros: !value,
        }
    }

    /// Bits common to a complete set of alternatives. An empty list
    /// supplies no information. The alternatives need not be sorted.
    pub fn from_values(values: &[u32]) -> Self {
        values
            .iter()
            .copied()
            .map(Self::constant)
            .reduce(Self::join)
            .unwrap_or(Self::UNKNOWN)
    }

    /// Bits known to be set on every arrival.
    pub const fn ones(self) -> u32 {
        self.ones
    }

    /// Bits known to be clear on every arrival.
    pub const fn zeros(self) -> u32 {
        self.zeros
    }

    /// Retain only facts shared by both sets of possibilities.
    pub const fn join(self, other: Self) -> Self {
        Self {
            ones: self.ones & other.ones,
            zeros: self.zeros & other.zeros,
        }
    }

    /// The exact result of bitwise AND with a mask, if every selected
    /// bit is known. A zero mask always gives zero.
    pub fn masked(self, mask: u32) -> Option<u32> {
        (mask & !(self.ones | self.zeros) == 0).then_some(self.ones & mask)
    }

    fn interval(min: u32, max: u32) -> Self {
        if min > max {
            return Self::UNKNOWN;
        }
        if min == max {
            return Self::constant(min);
        }
        // Every bit below the common prefix changes somewhere inside
        // the interval, even when the endpoints agree at that bit.
        let variable = u32::MAX >> (min ^ max).leading_zeros();
        Self {
            ones: min & !variable,
            zeros: !min & !variable,
        }
    }
}

impl<L> RegisterValue<L> {
    /// Bits implied by the numeric value alone. A register snapshot
    /// can retain more bits than its widened interval.
    pub fn known_bits(&self) -> KnownBits {
        match *self {
            Self::Constant(n) => KnownBits::constant(n),
            Self::UnsignedRange { min, max } => KnownBits::interval(min, max),
            Self::Unknown | Self::EntryOffset { .. } => KnownBits::UNKNOWN,
        }
    }
}
