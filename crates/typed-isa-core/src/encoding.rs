//! Allocation-free lowering of one instruction.
use crate::TypedIsa;
use std::fmt;
use std::num::NonZeroUsize;

/// Failure to encode into caller storage. Neither case changes the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeIntoError<E> {
    /// The profile rejected the instruction before checking the buffer.
    Encode(E),
    /// The complete instruction would not fit.
    BufferTooSmall {
        /// Number of bytes occupied by the chosen encoding.
        needed: usize,
        /// Number of bytes in the supplied destination.
        available: usize,
    },
}

impl<E: fmt::Display> fmt::Display for EncodeIntoError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Encode(error) => error.fmt(f),
            Self::BufferTooSmall { needed, available } => {
                write!(
                    f,
                    "instruction needs {needed} bytes, buffer has {available}"
                )
            }
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for EncodeIntoError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Encode(error) => Some(error),
            Self::BufferTooSmall { .. } => None,
        }
    }
}

/// Lower one placed instruction without allocating intermediate or result bytes.
///
/// Implementers must perform all checks of [TypedIsa::encode_one], in the
/// same order, before invoking the consumer. The caller owns any work done
/// by the consumer. Use [UnplacedEncode] only when no placement is intended.
pub trait InlineEncode: TypedIsa {
    /// Lend the exact nonempty encoding to `consume` once on success.
    /// On failure, return the profile error without calling `consume`.
    fn with_encoded<R>(
        instruction: &Self::Instruction,
        at: &Self::CodeLocation,
        consume: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, Self::EncodeError>;

    /// Write one complete instruction and return its length.
    ///
    /// Bytes beyond the returned count are unchanged. On any error the
    /// whole output is unchanged, even if a multiword instruction partly
    /// fits. An invalid instruction or placement takes precedence over
    /// insufficient space.
    fn encode_into(
        instruction: &Self::Instruction,
        at: &Self::CodeLocation,
        output: &mut [u8],
    ) -> Result<NonZeroUsize, EncodeIntoError<Self::EncodeError>> {
        Self::with_encoded(instruction, at, |bytes| copy(bytes, output))
            .map_err(EncodeIntoError::Encode)?
    }
}

/// A profile whose instructions can all be serialized without choosing a PC.
///
/// This capability checks the operands and selected encoding mode. It gives
/// no placement guarantee. Profiles with absolute targets that must be
/// converted to PC-relative fields require [InlineEncode] with a location.
pub trait UnplacedEncode: InlineEncode {
    /// Lend one complete unplaced encoding without allocating.
    /// Invoke `consume` once on success and never on failure.
    fn with_unplaced<R>(
        instruction: &Self::Instruction,
        consume: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, Self::EncodeError>;

    /// Write the unplaced encoding, with the same destination and error
    /// guarantees as [InlineEncode::encode_into]. No location is checked.
    fn encode_unplaced_into(
        instruction: &Self::Instruction,
        output: &mut [u8],
    ) -> Result<NonZeroUsize, EncodeIntoError<Self::EncodeError>> {
        Self::with_unplaced(instruction, |bytes| copy(bytes, output))
            .map_err(EncodeIntoError::Encode)?
    }
}

fn copy<E>(bytes: &[u8], output: &mut [u8]) -> Result<NonZeroUsize, EncodeIntoError<E>> {
    let len = NonZeroUsize::new(bytes.len()).expect("instruction bytes are non-empty");
    let available = output.len();
    let prefix = output
        .get_mut(..len.get())
        .ok_or(EncodeIntoError::BufferTooSmall {
            needed: len.get(),
            available,
        })?;
    prefix.copy_from_slice(bytes);
    Ok(len)
}

#[cfg(kani)]
mod proofs;
