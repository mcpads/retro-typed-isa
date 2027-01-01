//! Check references against independently declared data objects in one
//! 32-bit byte space. The caller selects each object by its intended role
//! and establishes address mapping, aliases and the set of relevant indices.

use crate::{ByteSpan, alignment};
use std::ops::RangeInclusive;

mod strided;
pub use strided::StridedSpan;
#[cfg(kani)]
mod proofs;

/// Failure to establish a table layout or one of its uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// Empty layout, address overflow or unsatisfied alignment.
    #[error(transparent)]
    Layout(#[from] alignment::Error),
    /// The pointer does not name the declared first byte.
    #[error("table pointer {actual:#010x}, expected {expected:#010x}")]
    Pointer {
        /// Declared start.
        expected: u32,
        /// Observed pointer.
        actual: u32,
    },
    /// The supplied record count differs from the declaration.
    #[error("record count {actual}, expected {expected}")]
    Count {
        /// Declared record count.
        expected: u32,
        /// Observed record count.
        actual: u32,
    },
    /// A selected record lies outside the table.
    #[error("index {index} outside {count} records")]
    Index {
        /// Requested index or upper endpoint.
        index: u32,
        /// Declared record count.
        count: u32,
    },
    /// A requested field extends beyond its record.
    #[error("{width} bytes at offset {offset} exceed a {stride}-byte record")]
    Field {
        /// Byte offset from the record start.
        offset: u32,
        /// Field width in bytes.
        width: u32,
        /// Declared record size in bytes.
        stride: u32,
    },
    /// A resolved access touches bytes outside the selected record.
    #[error("access {:#010x}..={:#010x} outside record {index} ({:#010x}..={:#010x})",
        .access.first(), .access.last(), .record.first(), .record.last())]
    Access {
        /// Selected record index.
        index: u32,
        /// Declared record extent.
        record: ByteSpan,
        /// Observed access extent.
        access: ByteSpan,
    },
    /// Two allocations required to be disjoint share at least one byte.
    #[error("objects {left} and {right} overlap at {address:#010x}")]
    Overlap {
        /// Input position of the earlier allocation in address order.
        left: usize,
        /// Input position of the later allocation in address order.
        right: usize,
        /// First shared byte.
        address: u32,
    },
}

/// A nonempty array of fixed-size records. Use one record for a single
/// allocation. Construct this from the expected layout before checking
/// pointers or counts recovered from the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Table {
    bytes: ByteSpan,
    count: u32,
    stride: u32,
}

impl Table {
    /// Declare `count` records of `stride` bytes each, including any padding.
    /// The last byte may be `u32::MAX`. No alignment is assumed.
    pub fn new(base: u32, count: u32, stride: u32) -> Result<Self, Error> {
        let last = count
            .checked_sub(1)
            .ok_or(alignment::Error::InvalidLayout)?;
        let bytes = alignment::check_indexed(base, 0..=last, stride, stride, 1)?;
        Ok(Self {
            bytes,
            count,
            stride,
        })
    }

    /// All bytes reserved for the table.
    pub fn bytes(self) -> ByteSpan {
        self.bytes
    }

    /// Borrow every complete record together with its logical start.
    /// Check the width and the entire slice before yielding the first row.
    /// `N` includes any padding. The caller interprets byte order, alignment
    /// and the meaning of the bytes independently of the layout.
    pub fn records<const N: usize>(
        self,
        data: &[u8],
    ) -> Result<impl DoubleEndedIterator<Item = (u32, &[u8; N])> + ExactSizeIterator + Clone, Error>
    {
        self.check_records(N, data.len())?;
        Ok(data.chunks_exact(N).enumerate().map(move |(i, bytes)| {
            // Construction checked even the final byte of the last record.
            let start = self.bytes.first() + i as u32 * self.stride;
            (start, bytes.try_into().expect("exact record width"))
        }))
    }

    pub(crate) fn check_records(self, width: usize, len: usize) -> Result<(), Error> {
        if u32::try_from(width) != Ok(self.stride) || !len.is_multiple_of(width) {
            return Err(alignment::Error::InvalidLayout.into());
        }
        let count = u32::try_from(len / width).map_err(|_| alignment::Error::Overflow)?;
        self.check_count(count)
    }

    /// Check a reference to the entire table, including its exact count.
    pub fn check_target(self, pointer: u32, count: u32) -> Result<(), Error> {
        if pointer != self.bytes.first() {
            return Err(Error::Pointer {
                expected: self.bytes.first(),
                actual: pointer,
            });
        }
        self.check_count(count)
    }

    fn check_count(self, count: u32) -> Result<(), Error> {
        if count != self.count {
            return Err(Error::Count {
                expected: self.count,
                actual: count,
            });
        }
        Ok(())
    }

    /// Bound the same field across consecutive records in constant time.
    /// Every start must meet `alignment`. The result includes gaps between
    /// fields and must not be used as permission to access those gaps.
    pub fn field(
        self,
        indices: RangeInclusive<u32>,
        offset: u32,
        width: u32,
        alignment: u32,
    ) -> Result<ByteSpan, Error> {
        Ok(self
            .field_spans(indices, offset, width, alignment)?
            .extent())
    }

    /// Select only the field bytes in each record, excluding gaps.
    /// Use [crate::memory::Policy::check_strided] to check permissions.
    pub fn field_spans(
        self,
        indices: RangeInclusive<u32>,
        offset: u32,
        width: u32,
        alignment: u32,
    ) -> Result<StridedSpan, Error> {
        if indices.is_empty() || width == 0 {
            return Err(alignment::Error::InvalidLayout.into());
        }
        if *indices.end() >= self.count {
            return Err(Error::Index {
                index: *indices.end(),
                count: self.count,
            });
        }
        if self.stride.checked_sub(offset).is_none_or(|n| width > n) {
            return Err(Error::Field {
                offset,
                width,
                stride: self.stride,
            });
        }
        // The field fits in the first record, whose last byte was checked at construction.
        let base = self.bytes.first() + offset;
        Ok(StridedSpan::new(
            base,
            indices,
            self.stride,
            width,
            alignment,
        )?)
    }

    /// Check every byte of a resolved operand against its intended record.
    /// Use [Self::field] and compare spans for an exact field requirement.
    pub fn check_access(self, index: u32, access: ByteSpan) -> Result<(), Error> {
        let record = self.field(index..=index, 0, self.stride, 1)?;
        if !record.contains(access) {
            return Err(Error::Access {
                index,
                record,
                access,
            });
        }
        Ok(())
    }
}

/// Require distinct allocations, in any order. Supply shared storage once
/// and check its references separately. Errors refer to input positions.
pub fn check_disjoint(objects: &[ByteSpan]) -> Result<(), Error> {
    disjoint_order(objects).map(|_| ())
}

pub(crate) fn disjoint_order(objects: &[ByteSpan]) -> Result<Vec<usize>, Error> {
    let mut order: Vec<_> = (0..objects.len()).collect();
    order.sort_unstable_by_key(|&i| (objects[i].first(), i));
    for pair in order.windows(2) {
        let (left, right) = (pair[0], pair[1]);
        if objects[left].overlaps(objects[right]) {
            return Err(Error::Overlap {
                left,
                right,
                address: objects[right].first(),
            });
        }
    }
    Ok(order)
}
