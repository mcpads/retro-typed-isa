//! Check write aliases under an explicit, fixed CPU-to-storage map.
use super::{
    ByteSpan, ImageError, ImagePart, LocatedPoint, MemoryProfile, Policy, PreparedImage,
    RegisterAnalysis, Violation,
};
use std::hash::Hash;

#[cfg(any(feature = "z80-core", feature = "w65c816", feature = "huc6280"))]
mod blocks;
#[cfg(feature = "huc6280")]
pub(super) mod pages;
#[cfg(any(
    feature = "allegrex-core",
    feature = "arm7tdmi",
    feature = "m68000-core",
    feature = "psx-r3000a-core",
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "w65c816",
    feature = "z80-core"
))]
pub(crate) mod stack;
mod windows;
use windows::{Piece, Windows};

/// A contiguous logical view of storage. The caller assigns space IDs.
/// Windows can mirror any portion of the same space in any order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageWindow {
    /// Inclusive CPU byte interval.
    pub logical: ByteSpan,
    /// Identity of the underlying storage, shared by all its views.
    pub space: u32,
    /// Byte in that space corresponding to `logical.first()`.
    pub offset: u32,
}

/// A map cannot establish the identity of all protected bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StorageError {
    /// A supplied instruction can change the CPU mapping during execution.
    #[cfg(any(
        feature = "huc6280",
        feature = "vr4300",
        feature = "r5900",
        feature = "powerpc-gekko-750cl",
        feature = "i386"
    ))]
    #[error("input {0} can change the fixed mapping")]
    MappingChange(usize),
    /// Two windows claim the same logical byte.
    #[error(transparent)]
    Windows(#[from] crate::bounds::Error),
    /// The last storage offset exceeds the 32-bit space.
    #[error("storage offset overflow in window {0}")]
    Overflow(usize),
    /// A required inventory, protection, exception or transfer byte has a gap.
    #[error("no storage window for required byte {0:#010x}")]
    Unmapped(u32),
    /// Two bytes of the fixed inventory would occupy the same storage.
    #[error("fixed bytes {first:#010x} and {second:#010x} alias")]
    Overlap {
        /// Logical byte of one instruction or literal.
        first: u32,
        /// Distinct logical byte of the same or another item.
        second: u32,
    },
    /// A writable exception aliases code or a literal.
    #[error("exception {exception} in region {region} aliases fixed byte {address:#010x}")]
    Exception {
        /// Original region index.
        region: usize,
        /// Index in that region's exceptions.
        exception: usize,
        /// Protected logical byte.
        address: u32,
    },
}

/// Source of protection for a write through a different logical address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageTarget {
    /// Instruction, literal or image region.
    Image(ImagePart),
    /// Index in [Policy::protected].
    Protected(usize),
}

impl std::fmt::Display for StorageTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Image(part) => std::fmt::Display::fmt(part, f),
            Self::Protected(i) => write!(f, "protected policy range {i}"),
        }
    }
}

/// Failure of either the ordinary logical checks or the storage check.
#[derive(Debug, thiserror::Error)]
pub enum MappedError<E: std::error::Error + 'static> {
    /// A logical permission, flow or image check failed.
    #[error(transparent)]
    Image(#[from] ImageError<E>),
    /// The caller supplied no storage identity for a written byte.
    #[error("input {input}, operand {operand} writes unmapped byte {address:#010x}")]
    Unmapped {
        /// Original instruction index.
        input: usize,
        /// Operand index including split portions.
        operand: usize,
        /// First missing logical byte.
        address: u32,
    },
    /// A logical permission would allow a write through another view.
    #[error(
        "input {input}, operand {operand} writes {address:#010x}, alias of {target} at {alias:#010x}"
    )]
    Alias {
        /// Original instruction index.
        input: usize,
        /// Operand index including split portions.
        operand: usize,
        /// Logical byte written.
        address: u32,
        /// Logical address in the protected view.
        alias: u32,
        /// Protection declaration occupying that byte.
        target: StorageTarget,
    },
}

impl<E: std::error::Error + 'static> From<Violation> for MappedError<E> {
    fn from(value: Violation) -> Self {
        Self::Image(ImageError::Memory(value))
    }
}

/// An inventory and logical policy under one explicit mapping. Construct
/// with [PreparedImage::map_storage]. Reuse only while the map is stable.
pub struct MappedImage<'a, S: MemoryProfile> {
    pub(super) image: &'a PreparedImage<'a, S>,
    pub(super) policy: Policy<'a>,
    windows: Windows,
    fixed: Vec<(Piece, ImagePart)>,
    protected: Vec<(Piece, StorageTarget)>,
}

impl<S: MemoryProfile> std::fmt::Debug for MappedImage<'_, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MappedImage")
            .field("image", &self.image)
            .field("policy", &self.policy)
            .field("windows", &self.windows)
            .finish_non_exhaustive()
    }
}

impl<S: MemoryProfile> PreparedImage<'_, S> {
    /// Project code, literals, image regions and policy protections into
    /// caller-declared storage. Each protected byte and each reachable
    /// write needs a mapping. Read permissions remain in logical space.
    /// Exceptions apply only to writes at their declared logical addresses.
    /// The fixed map must hold throughout. Any instruction identified
    /// by the selected profile as a mapping change (for example, a
    /// nonempty HuC6280 TAM) fails even if unreachable.
    pub fn map_storage<'a>(
        &'a self,
        windows: &[StorageWindow],
        policy: &Policy<'a>,
    ) -> Result<MappedImage<'a, S>, StorageError> {
        #[cfg(any(
            feature = "huc6280",
            feature = "vr4300",
            feature = "r5900",
            feature = "powerpc-gekko-750cl",
            feature = "i386"
        ))]
        if let Some(input) = self.code.iter().position(|(_, i)| S::changes_mapping(i)) {
            return Err(StorageError::MappingChange(input));
        }
        self.map_inventory(windows, policy)
    }

    fn map_inventory<'a>(
        &'a self,
        windows: &[StorageWindow],
        policy: &Policy<'a>,
    ) -> Result<MappedImage<'a, S>, StorageError> {
        let windows = Windows::new(windows)?;
        let mut fixed = Vec::with_capacity(self.spans.len());
        for (i, &span) in self.spans.iter().enumerate() {
            let parts = windows.project(span).map_err(StorageError::Unmapped)?;
            fixed.extend(parts.map(|p| (p, self.part(i))));
        }
        fixed.sort_by_key(|(p, _)| p.start());
        for pair in fixed.windows(2) {
            if let Some((first, second)) = pair[0].0.overlap(pair[1].0) {
                return Err(StorageError::Overlap { first, second });
            }
        }
        let mut mapped = MappedImage {
            image: self,
            policy: *policy,
            windows,
            fixed,
            protected: Vec::new(),
        };
        for (region, r) in self.regions.iter().enumerate() {
            mapped.protect(r.bytes, StorageTarget::Image(ImagePart::Region(region)))?;
            for (exception, &bytes) in r.exceptions.iter().enumerate() {
                let parts = mapped
                    .windows
                    .project(bytes)
                    .map_err(StorageError::Unmapped)?;
                for part in parts {
                    if let Some((_, address, _)) = mapped.fixed_overlap(part) {
                        return Err(StorageError::Exception {
                            region,
                            exception,
                            address,
                        });
                    }
                }
            }
        }
        for (i, &span) in policy.protected.iter().enumerate() {
            mapped.protect(span, StorageTarget::Protected(i))?;
        }
        Ok(mapped)
    }
}

impl<S: MemoryProfile> MappedImage<'_, S> {
    fn protect(&mut self, bytes: ByteSpan, target: StorageTarget) -> Result<(), StorageError> {
        let parts = self
            .windows
            .project(bytes)
            .map_err(StorageError::Unmapped)?;
        self.protected.extend(parts.map(|p| (p, target)));
        Ok(())
    }

    fn fixed_overlap(&self, piece: Piece) -> Option<(u32, u32, StorageTarget)> {
        // The projected fixed intervals are disjoint, including split spans.
        let i = self.fixed.partition_point(|(p, _)| p.end() < piece.start());
        let &(other, part) = self.fixed.get(i)?;
        let (address, alias) = piece.overlap(other)?;
        Some((address, alias, StorageTarget::Image(part)))
    }

    pub(super) fn external(&self, first: ByteSpan) -> bool {
        self.windows.project(first).is_ok_and(|parts| {
            parts
                .into_iter()
                .all(|piece| self.fixed_overlap(piece).is_none())
        })
    }

    fn conflict(&self, piece: Piece) -> Option<(u32, u32, StorageTarget)> {
        self.fixed_overlap(piece).or_else(|| {
            self.protected.iter().find_map(|&(other, target)| {
                let (address, alias) = piece.overlap(other)?;
                // This view already passed the logical whole-operand check.
                (address != alias).then_some((address, alias, target))
            })
        })
    }

    /// Run the same logical verification as [PreparedImage::verify] and
    /// reject every possible write to a protected alias.
    pub fn verify(
        &self,
        entry: S::AnalysisPoint,
        locations: &[S::Location],
        inputs: &[(S::Location, u32)],
    ) -> Result<RegisterAnalysis<S>, MappedError<S::SemanticError>>
    where
        S::CodeLocation: Hash,
        S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    {
        self.image.verify_with(
            entry,
            locations,
            inputs,
            &self.policy,
            |input, operand, bytes| self.check_alias(input, operand, bytes),
        )
    }

    // A dispatch prefix has a proved logical address on each arm. Reuse
    // both levels of write protection without relaxing ordinary graph checks.
    #[cfg(feature = "psx-r3000a")]
    pub(crate) fn check_dispatch_store(
        &self,
        input: usize,
        bytes: ByteSpan,
    ) -> Result<(), MappedError<S::SemanticError>>
    where
        S::CodeLocation: Hash,
        S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    {
        self.image
            .protect_writes(|i, op, b| self.check_alias(i, op, b))(input, 0, bytes)
    }

    pub(super) fn check_alias(
        &self,
        input: usize,
        operand: usize,
        bytes: ByteSpan,
    ) -> Result<(), MappedError<S::SemanticError>> {
        let mut pieces = self
            .windows
            .project(bytes)
            .map_err(|address| MappedError::Unmapped {
                input,
                operand,
                address,
            })?;
        if let Some((address, alias, target)) = pieces.find_map(|p| self.conflict(p)) {
            return Err(MappedError::Alias {
                input,
                operand,
                address,
                alias,
                target,
            });
        }
        Ok(())
    }
}
