use typed_isa_core::EdgeKind;

type Cause = Box<dyn std::error::Error + Send + Sync>;

/// Code inventory used to derive the failing fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inventory {
    /// Verified source bytes at the site.
    Original,
    /// Candidate from the checked assembler.
    Replacement,
    /// Sequence outside the site, by position in the retained slice.
    Retained(usize),
}

/// Preflight rejection. All offsets are byte offsets within the site.
/// Instruction and policy indices are zero-based.
#[derive(Debug, thiserror::Error)]
pub enum CheckError {
    /// Both byte sequences must cover the same nonempty site.
    #[error(
        "expected equal nonzero lengths, got {original} original and {replacement} replacement bytes"
    )]
    Extent {
        /// Original length.
        original: usize,
        /// Replacement length.
        replacement: usize,
    },
    /// An address is missing or aliases a preceding byte.
    #[error("unavailable or repeated address at site offset {offset:#x}")]
    Placement {
        /// First invalid offset, possibly the resume point.
        offset: usize,
    },
    /// The declared region cannot be decoded in full.
    #[error("{inventory:?} decode failed at {offset:#x}: {source}")]
    Decode {
        /// Offending region.
        inventory: Inventory,
        /// Start of the failing instruction.
        offset: usize,
        /// Profile decode failure.
        #[source]
        source: Cause,
    },
    /// The exact bytes cannot be reproduced by this profile.
    #[error("{inventory:?} instruction does not round-trip at {offset:#x}")]
    Encoding {
        /// Offending region.
        inventory: Inventory,
        /// Start of the failing instruction.
        offset: usize,
    },
    /// Replacement spans and decoded instructions disagree.
    #[error("missing, misplaced or inconsistent assembly span at {offset:#x}")]
    Span {
        /// First inconsistent offset.
        offset: usize,
    },
    /// A profile could not derive a complete inventory.
    #[error("{inventory:?} analysis failed: {source}")]
    Semantics {
        /// Offending region.
        inventory: Inventory,
        /// Indexed profile error.
        #[source]
        source: Cause,
    },
    /// A non-sequential action or slot needs a different policy.
    #[error("{inventory:?} control boundary at {offset:#x}")]
    Control {
        /// Offending region.
        inventory: Inventory,
        /// Start of the failing instruction.
        offset: usize,
    },
    /// Required fallthrough context was lost or disagrees with placement.
    #[error("{inventory:?} successor unavailable or inconsistent after {offset:#x}")]
    Successor {
        /// Offending region.
        inventory: Inventory,
        /// Start of the failing instruction.
        offset: usize,
    },
    /// A possible write overlaps a protected location.
    #[error("replacement instruction {instruction} may write protected location {protected}")]
    Clobber {
        /// Candidate instruction index.
        instruction: usize,
        /// Index in the protected location slice.
        protected: usize,
    },
    /// The ordered static reference inventory changed.
    #[error("replacement changes the static reference inventory")]
    ChangedReferences,
    /// A reference could not be mapped into the consumer's address spaces.
    #[error("unmapped reference at {inventory:?} instruction {instruction}")]
    UnmappedReference {
        /// Offending region.
        inventory: Inventory,
        /// Referencing instruction.
        instruction: usize,
    },
    /// A reference reaches at least one byte of the site.
    #[error("{inventory:?} instruction {instruction} references site offset {offset:#x}")]
    ReferenceOverlap {
        /// Offending region.
        inventory: Inventory,
        /// Referencing instruction.
        instruction: usize,
        /// First overlapping byte in reference order.
        offset: usize,
    },
    /// An independently declared entry reaches an interior byte or incompatible point.
    #[error("incompatible entry {index} at site offset {offset:#x}")]
    Entry {
        /// Index in the declared entries.
        index: usize,
        /// Mapped byte offset.
        offset: usize,
    },
    /// A retained instruction starts on a byte to be replaced.
    #[error(
        "retained sequence {index} instruction {instruction} starts at site offset {offset:#x}"
    )]
    RetainedOverlap {
        /// Retained sequence index.
        index: usize,
        /// Conflicting instruction.
        instruction: usize,
        /// Mapped byte offset.
        offset: usize,
    },
    /// A retained edge reaches an incompatible entry or depends on slot composition.
    #[error(
        "retained sequence {index} instruction {instruction} has incompatible {kind:?} to site offset {offset:#x}"
    )]
    Incoming {
        /// Retained sequence index.
        index: usize,
        /// Source instruction index.
        instruction: usize,
        /// Role of the destination.
        kind: EdgeKind,
        /// Mapped byte offset.
        offset: usize,
    },
    /// A retained transfer has no fixed destination in the selected profile.
    #[error("unresolved control in retained sequence {index} at instruction {instruction}")]
    UnresolvedControl {
        /// Retained sequence index.
        index: usize,
        /// Source instruction index.
        instruction: usize,
    },
}
