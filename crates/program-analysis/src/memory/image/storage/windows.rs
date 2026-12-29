use super::{ByteSpan, StorageError, StorageWindow};
use crate::bounds;

/// Each window is a translation. Neighboring windows may target unrelated
/// offsets or spaces. Only the logical intervals must be disjoint.
#[derive(Debug)]
pub(super) struct Windows(Vec<StorageWindow>);

impl Windows {
    pub(super) fn new(input: &[StorageWindow]) -> Result<Self, StorageError> {
        let mut logical = Vec::with_capacity(input.len());
        for (i, window) in input.iter().enumerate() {
            let bytes = window.logical;
            window
                .offset
                .checked_add(bytes.last() - bytes.first())
                .ok_or(StorageError::Overflow(i))?;
            logical.push(bytes);
        }
        let order = bounds::disjoint_order(&logical)?;
        Ok(Self(order.into_iter().map(|i| input[i]).collect()))
    }

    // Locate the entire cover before returning any piece. The error names
    // the first unmapped address. The last byte may be u32::MAX.
    pub(super) fn project(&self, bytes: ByteSpan) -> Result<impl Iterator<Item = Piece> + '_, u32> {
        let start = self.0.partition_point(|w| w.logical.last() < bytes.first());
        let mut next = bytes.first();
        for (index, w) in self.0.iter().enumerate().skip(start) {
            if w.logical.first() > next {
                break;
            }
            if w.logical.last() >= bytes.last() {
                return Ok(self.0[start..=index].iter().map(move |w| {
                    let logical = bytes.first().max(w.logical.first());
                    let end = bytes.last().min(w.logical.last());
                    Piece {
                        space: w.space,
                        first: w.offset + (logical - w.logical.first()),
                        last: w.offset + (end - w.logical.first()),
                        logical,
                    }
                }));
            }
            next = w.logical.last() + 1;
        }
        Err(next)
    }
}

/// A single contiguous projected interval, with its logical origin.
#[derive(Clone, Copy, Debug)]
pub(super) struct Piece {
    space: u32,
    first: u32,
    last: u32,
    logical: u32,
}

impl Piece {
    #[cfg(feature = "huc6280")]
    pub(super) fn bus(logical: u32, bus: ByteSpan) -> Self {
        Self {
            space: 0,
            first: bus.first(),
            last: bus.last(),
            logical,
        }
    }

    pub(super) fn start(self) -> (u32, u32) {
        (self.space, self.first)
    }

    pub(super) fn end(self) -> (u32, u32) {
        (self.space, self.last)
    }

    /// Return the two logical addresses of the first shared storage byte.
    pub(super) fn overlap(self, other: Self) -> Option<(u32, u32)> {
        let offset = self.first.max(other.first);
        (self.space == other.space && offset <= self.last.min(other.last)).then(|| {
            (
                self.logical + (offset - self.first),
                other.logical + (offset - other.first),
            )
        })
    }
}

#[cfg(kani)]
mod proofs;
