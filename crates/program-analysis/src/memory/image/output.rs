//! Compare a fixed analysis inventory with independently mapped output bytes.
use super::{ImagePart, MemoryProfile, PreparedImage};
use std::collections::HashMap;

/// Failure to establish the exact bytes consumed by an analysis.
///
/// The address retains its original CPU width. Prepared images use the
/// default `u32`. A function set can also use `u16` or `u64`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OutputError<A = u32> {
    /// No instructions were supplied.
    #[error("empty instruction inventory")]
    Empty,
    /// A CPU byte has no file position in the supplied mapping.
    #[error("unmapped {part} byte at {address:#010x}")]
    Unmapped {
        /// Original inventory item.
        part: ImagePart,
        /// Missing logical byte.
        address: A,
    },
    /// The mapped byte is outside the supplied snapshot.
    #[error("{part} byte at {address:#010x} maps beyond the output at {offset:#x}")]
    Outside {
        /// Original inventory item.
        part: ImagePart,
        /// Logical byte.
        address: A,
        /// Requested file position.
        offset: usize,
    },
    /// Two fixed bytes claim the same output position.
    #[error("bytes {first:#010x} and {second:#010x} both map to output offset {offset:#x}")]
    Collision {
        /// Earlier logical byte in inventory order.
        first: A,
        /// Current logical byte.
        second: A,
        /// Shared file position.
        offset: usize,
    },
    /// The installed value differs from the one supplied to the analysis.
    #[error(
        "{part} byte at {address:#010x} (offset {offset:#x}): expected {expected:#04x}, found {actual:#04x}"
    )]
    Mismatch {
        /// Original inventory item.
        part: ImagePart,
        /// Logical byte.
        address: A,
        /// Mapped file position.
        offset: usize,
        /// Encoded instruction byte or declared literal byte.
        expected: u8,
        /// Byte read from the supplied output.
        actual: u8,
    },
    /// The encoding fails exact decoding at the declared location.
    #[error("output does not decode to instruction {0} with its declared extent")]
    Decode(usize),
}

impl<S: MemoryProfile> PreparedImage<'_, S> {
    /// Compare all instruction bytes and literal words with one output.
    /// Map each logical byte separately, including unused words and bytes
    /// outside the reachable graph. Each fixed byte needs its own offset.
    /// Supply the mapping independently of the output. The comparison
    /// does not check the original image, write plan or device aliases.
    pub fn check_output(
        &self,
        output: &[u8],
        offset: impl Fn(u32) -> Option<usize>,
    ) -> Result<(), OutputError> {
        let mut checker = Checker::new(output, offset);
        self.check_bytes(|part, address, expected| checker.byte(part, address, expected))
    }

    /// Check a snapshot whose first byte has logical address `base`.
    ///
    /// The caller establishes this layout. The offset of each fixed byte
    /// is its address minus `base`, without wrapping. A lower address is
    /// unmapped. A mapped byte past the slice is outside the output. Gaps
    /// are ignored and diagnostics use offsets relative to this slice.
    /// Use [Self::check_output] for arbitrary file positions.
    ///
    /// ```
    /// # #[cfg(feature = "sh2-core")]
    /// # {
    /// use program_analysis::memory::Image;
    /// use sh2::{Instruction::Nop, Sh2};
    /// let code = [(0x1000, Nop), (0x1004, Nop)];
    /// let prepared = Image::<Sh2>::new(&code).prepare().unwrap();
    /// // One header byte, then the first NOP, a gap, and the second NOP.
    /// let file = [0x7e, 0, 9, 0x11, 0x22, 0, 9];
    /// prepared.check_linear_output(&file[1..], 0x1000).unwrap();
    /// # }
    /// ```
    pub fn check_linear_output(&self, output: &[u8], base: u32) -> Result<(), OutputError> {
        // Preparation requires distinct logical bytes across the complete
        // inventory. Subtraction of one fixed base preserves that property.
        self.check_bytes(|part, address, expected| {
            compare(
                output,
                part,
                address,
                expected,
                linear_offset(base, address),
                |_| None,
            )
        })
    }

    fn check_bytes(
        &self,
        mut check: impl FnMut(ImagePart, u32, u8) -> Result<(), OutputError>,
    ) -> Result<(), OutputError> {
        if self.code.is_empty() {
            return Err(OutputError::Empty);
        }
        let mut encodings = self.encoded.as_slice();
        for (i, &span) in self.spans.iter().enumerate() {
            let part = self.part(i);
            let bytes = if i < self.code.len() {
                let size = (span.last() - span.first()) as usize + 1;
                let (bytes, remaining) = encodings.split_at(size);
                encodings = remaining;
                bytes
            } else {
                &self.pool[&span.first()]
            };
            for (address, &expected) in (span.first()..=span.last()).zip(bytes) {
                check(part, address, expected)?;
            }
            // Equality above establishes the installed bytes in CPU order,
            // even when neighboring addresses map to separate file ranges.
            if let Some((pc, ins)) = self.code.get(i) {
                let exact = S::with_decoded(bytes, pc, |op, source| &op == ins && source == bytes)
                    .map_err(|_| OutputError::Decode(i))?;
                if !exact {
                    return Err(OutputError::Decode(i));
                }
            }
        }
        Ok(())
    }
}

fn linear_offset(base: u32, address: u32) -> Option<usize> {
    usize::try_from(address.checked_sub(base)?).ok()
}

// One instance spans the whole inventory, including separate definitions
// and literal pools. Equal values never make a position reusable.
pub(crate) struct Checker<'a, A, F> {
    output: &'a [u8],
    offset: F,
    seen: HashMap<usize, A>,
}

impl<'a, A: Copy, F: Fn(A) -> Option<usize>> Checker<'a, A, F> {
    pub(crate) fn new(output: &'a [u8], offset: F) -> Self {
        Self {
            output,
            offset,
            seen: HashMap::new(),
        }
    }

    pub(crate) fn byte(
        &mut self,
        part: ImagePart,
        address: A,
        expected: u8,
    ) -> Result<(), OutputError<A>> {
        compare(
            self.output,
            part,
            address,
            expected,
            (self.offset)(address),
            |offset| self.seen.insert(offset, address),
        )
    }
}

fn compare<A: Copy>(
    output: &[u8],
    part: ImagePart,
    address: A,
    expected: u8,
    mapped: Option<usize>,
    claim: impl FnOnce(usize) -> Option<A>,
) -> Result<(), OutputError<A>> {
    let offset = mapped.ok_or(OutputError::Unmapped { part, address })?;
    let &actual = output.get(offset).ok_or(OutputError::Outside {
        part,
        address,
        offset,
    })?;
    if let Some(first) = claim(offset) {
        return Err(OutputError::Collision {
            first,
            second: address,
            offset,
        });
    }
    if actual != expected {
        return Err(OutputError::Mismatch {
            part,
            address,
            offset,
            expected,
            actual,
        });
    }
    Ok(())
}

#[cfg(kani)]
mod proofs;
