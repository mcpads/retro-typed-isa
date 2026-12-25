//! Compare a fixed analysis inventory with independently mapped output bytes.
use super::{ImagePart, MemoryProfile, PreparedImage};
use std::collections::HashMap;

/// Failure to establish the exact bytes consumed by an analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OutputError {
    /// No instructions were supplied.
    #[error("empty instruction inventory")]
    Empty,
    /// A CPU byte has no file position in the supplied mapping.
    #[error("unmapped {part} byte at {address:#010x}")]
    Unmapped {
        /// Original inventory item.
        part: ImagePart,
        /// Missing logical byte.
        address: u32,
    },
    /// The mapped byte is outside the supplied snapshot.
    #[error("{part} byte at {address:#010x} maps beyond the output at {offset:#x}")]
    Outside {
        /// Original inventory item.
        part: ImagePart,
        /// Logical byte.
        address: u32,
        /// Requested file position.
        offset: usize,
    },
    /// Two fixed bytes claim the same output position.
    #[error("bytes {first:#010x} and {second:#010x} both map to output offset {offset:#x}")]
    Collision {
        /// Earlier logical byte in inventory order.
        first: u32,
        /// Current logical byte.
        second: u32,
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
        address: u32,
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
        if self.code.is_empty() {
            return Err(OutputError::Empty);
        }
        let mut seen = HashMap::new();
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
                let offset = offset(address).ok_or(OutputError::Unmapped { part, address })?;
                let &actual = output.get(offset).ok_or(OutputError::Outside {
                    part,
                    address,
                    offset,
                })?;
                if let Some(first) = seen.insert(offset, address) {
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
            }
            // Equality above establishes the installed bytes in CPU order,
            // even when neighboring addresses map to separate file ranges.
            if let Some((pc, ins)) = self.code.get(i) {
                let decoded = S::decode_one(bytes, pc).map_err(|_| OutputError::Decode(i))?;
                if decoded.instruction() != ins || decoded.source().as_slice() != bytes {
                    return Err(OutputError::Decode(i));
                }
            }
        }
        Ok(())
    }
}
