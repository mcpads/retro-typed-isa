//! Static facts for a single instruction in a byte stream.

use crate::{DecodedInstruction, ProfileSemantics, StaticSemantics, TypedIsa};
use std::{error::Error, fmt, num::NonZeroUsize};

/// Exact consumed bytes, typed instruction, and its facts at the source site.
pub type DecodedSemanticsResult<P> = Result<
    (
        DecodedInstruction<<P as TypedIsa>::Instruction>,
        ProfileSemantics<P>,
    ),
    SourceSemanticsError<
        <P as TypedIsa>::DecodeError,
        <P as TypedIsa>::EncodeError,
        <P as StaticSemantics>::SemanticError,
    >,
>;

/// Failure to relate source bytes to a placed instruction's static meaning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceSemanticsError<D, E, S> {
    /// Strict decoding failed at the supplied point.
    Decode(D),
    /// The decoded instruction cannot be lowered at that point.
    Encode(E),
    /// The profile cannot use the canonical instruction's PC rules at this source length.
    LengthMismatch {
        /// Number of bytes consumed by the decoder.
        decoded: NonZeroUsize,
        /// Number of bytes occupied by the canonical encoding.
        encoded: NonZeroUsize,
    },
    /// Static analysis rejected the instruction or context.
    Semantics(S),
}

impl<D: fmt::Display, E: fmt::Display, S: fmt::Display> fmt::Display
    for SourceSemanticsError<D, E, S>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decode(e) => write!(f, "source decode failed: {e}"),
            Self::Encode(e) => write!(f, "source lowering failed: {e}"),
            Self::LengthMismatch { decoded, encoded } => write!(
                f,
                "source occupies {decoded} bytes but the typed instruction occupies {encoded}"
            ),
            Self::Semantics(e) => write!(f, "source semantics failed: {e}"),
        }
    }
}

impl<D: Error + 'static, E: Error + 'static, S: Error + 'static> Error
    for SourceSemanticsError<D, E, S>
{
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Decode(e) => Some(e),
            Self::Encode(e) => Some(e),
            Self::Semantics(e) => Some(e),
            Self::LengthMismatch { .. } => None,
        }
    }
}
