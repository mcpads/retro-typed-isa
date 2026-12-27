//! One family of transfers with a fixed byte stride and width.
use crate::{ByteSpan, alignment};
use std::ops::RangeInclusive;

/// Exact byte ranges of a nonempty, aligned, nonwrapping progression.
/// The original index is preserved even when the lower bound is nonzero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StridedSpan {
    first: u32,
    last: u32,
    extent: ByteSpan,
    stride: u32,
    width: u32,
}

impl StridedSpan {
    /// Select `width` bytes at every `base + i * stride` for the given
    /// inclusive indices. Apply the layout rules of [alignment::check_indexed].
    pub fn new(
        base: u32,
        indices: RangeInclusive<u32>,
        stride: u32,
        width: u32,
        alignment: u32,
    ) -> Result<Self, alignment::Error> {
        let (first, last) = (*indices.start(), *indices.end());
        let extent = alignment::check_indexed(base, indices, stride, width, alignment)?;
        Ok(Self {
            first,
            last,
            extent,
            stride,
            width,
        })
    }

    /// The original inclusive selection.
    pub fn indices(self) -> RangeInclusive<u32> {
        self.first..=self.last
    }

    /// The containing span, including any gaps between elements.
    pub fn extent(self) -> ByteSpan {
        self.extent
    }

    /// Exact bytes of a single selected element.
    pub fn element(self, index: u32) -> Option<ByteSpan> {
        if !self.indices().contains(&index) {
            return None;
        }
        // Construction checked the final start and the final byte.
        ByteSpan::new(
            self.extent.first() + (index - self.first) * self.stride,
            self.width,
        )
    }

    /// Lowest selected index that touches any byte in the interval.
    pub fn first_overlap(self, span: ByteSpan) -> Option<u32> {
        // A start overlaps if its last byte reaches the lower bound and
        // the start itself does not exceed the upper bound.
        self.starts_in(span.first().saturating_sub(self.width - 1), span.last())
            .map(|(i, _)| i)
    }

    /// Lowest common byte of two progressions, excluding gaps in both.
    /// Finds the first intersection without enumerating either table.
    pub fn first_shared_byte(self, other: Self) -> Option<u32> {
        // The intersection of two closed intervals starts at the later
        // of their starts, so it is enough to consider starts on each side.
        self.start_in(other)
            .into_iter()
            .chain(other.start_in(self))
            .min()
    }

    fn start_in(self, other: Self) -> Option<u32> {
        let (lo, hi) = self.starts_in(other.extent.first(), other.extent.last())?;
        let start = self.element(lo)?.first();
        let offset = u128::from(start - other.extent.first());
        let period = u128::from(other.stride);
        let width = u128::from(other.width);
        if offset % period < width {
            return Some(start);
        }
        // A whole number of periods preserves this miss for every
        // remaining start. This includes two fields of the same record.
        if self.stride.is_multiple_of(other.stride) {
            return None;
        }
        // Within the other extent, a start x is covered when its offset
        // modulo the other stride is less than the other width. Adding
        // period-width carries into the next period exactly for a miss.
        let step = u128::from(self.stride);
        let hits = |n| {
            let misses = floor_sum(n, period, step, offset + period - width)
                - floor_sum(n, period, step, offset);
            misses < n
        };
        let mut low = 1;
        let mut high = u128::from(hi - lo) + 1;
        if !hits(high) {
            return None;
        }
        // The first start missed. Search for the shortest prefix with a hit.
        while low + 1 < high {
            let mid = (low + high) / 2;
            if hits(mid) {
                high = mid;
            } else {
                low = mid;
            }
        }
        u32::try_from(u128::from(start) + (high - 1) * step).ok()
    }

    // Invert the progression on a closed interval of eligible starts.
    fn starts_in(self, lo: u32, hi: u32) -> Option<(u32, u32)> {
        let base = self.extent.first();
        let first = lo.saturating_sub(base).div_ceil(self.stride);
        let last = (hi.checked_sub(base)? / self.stride).min(self.last - self.first);
        (first <= last).then(|| (self.first + first, self.first + last))
    }

    pub(crate) fn first_outside(self, allowed: &[ByteSpan]) -> Option<u32> {
        // Project each permission independently. Adjacent permissions
        // cannot be assembled into authorization for a wider transfer.
        let mut runs = allowed
            .iter()
            .filter_map(|a| self.starts_in(a.first(), a.last().checked_sub(self.width - 1)?))
            .collect::<Vec<_>>();
        runs.sort_unstable();
        let mut next = self.first;
        for (lo, hi) in runs {
            if lo > next {
                break;
            }
            if hi == self.last {
                return None;
            }
            next = next.max(hi + 1);
        }
        Some(next)
    }
}

// Sum floor((step*i + offset) / period) for 0 <= i < n.
// Inputs come from checked 32-bit spans. Use widened products so that
// even 2^32 terms and the triangular-number intermediate fit.
fn floor_sum(mut n: u128, mut period: u128, mut step: u128, mut offset: u128) -> u128 {
    let mut total = 0;
    loop {
        total += n * (n - 1) / 2 * (step / period) + n * (offset / period);
        step %= period;
        offset %= period;
        let top = step * (n - 1) + offset;
        let rows = top / period;
        if rows == 0 {
            return total;
        }
        // Count by row from the highest multiple of period down. Each
        // row has one last point plus floor(remaining distance / step)
        // earlier points. The new positive period is strictly smaller.
        total += rows;
        n = rows;
        offset = top % period;
        std::mem::swap(&mut step, &mut period);
    }
}

#[cfg(kani)]
mod proofs;
