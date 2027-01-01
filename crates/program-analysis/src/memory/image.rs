//! Check writes against the exact input image that supplied the analysis.
//! An instruction supplied in the inventory is protected even when this
//! particular entry cannot reach it.
use super::{MemoryProfile, Policy, Violation};
use crate::{AnalysisError, ByteSpan, RegisterAnalysis, RegisterProfile, bounds};
use std::{collections::BTreeMap, hash::Hash};
use typed_isa_core::LocatedPoint;

mod certificates;
pub use certificates::{CertificateBatchError, ImageCertificate};
mod completion;
mod entries;
#[cfg(any(
    feature = "powerpc-gekko-750cl",
    feature = "vr4300",
    feature = "r5900",
    feature = "i386",
    feature = "v30",
    feature = "v810",
    feature = "tlcs900h",
    feature = "allegrex-core",
    feature = "arm7tdmi",
    feature = "psx-r3000a-core",
    feature = "m68000-core",
    feature = "huc6280",
    feature = "rp2a03",
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "sm83-core",
    feature = "w65c816",
    feature = "z80-core"
))]
mod guarded;
#[cfg(feature = "i386")]
mod segmented;
#[cfg(feature = "i386")]
pub use segmented::{MappedSegmentedImage, SegmentedImage};
pub(crate) mod output;
#[cfg(any(feature = "z80-core", feature = "w65c816"))]
mod repeats;
pub(crate) mod storage;
#[cfg(feature = "v30")]
mod strings;
#[cfg(any(
    feature = "allegrex-core",
    feature = "arm7tdmi",
    feature = "psx-r3000a-core",
    feature = "m68000-core",
    feature = "huc6280",
    feature = "rp2a03",
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "sm83-core",
    feature = "w65c816",
    feature = "z80-core"
))]
mod variants;
pub use completion::{AllowedExit, CompletionError, ImageContract};
pub use entries::{EntryErrors, EntryReport, ExitSite, ImageEntry};
pub use output::OutputError;
#[cfg(feature = "huc6280")]
pub use storage::pages::{
    GuardedPageCertificate, GuardedPageState, GuardedPagedAnalysis, PageAccess, PageCertificate,
    PageCertificateError, PageClaim, PageImageError, PagedAnalysis,
};
pub use storage::{MappedError, MappedImage, StorageError, StorageTarget, StorageWindow};

/// A code location in the logical byte space used for data permissions.
/// Reject an instruction that crosses a boundary in that coordinate system.
pub trait ImageAddress {
    /// Return every byte of one encoding, or None if it is not contiguous.
    fn instruction_bytes(&self, width: u32) -> Option<ByteSpan>;
}

impl ImageAddress for u32 {
    fn instruction_bytes(&self, width: u32) -> Option<ByteSpan> {
        ByteSpan::new(*self, width)
    }
}
impl ImageAddress for u16 {
    fn instruction_bytes(&self, width: u32) -> Option<ByteSpan> {
        let span = ByteSpan::new(u32::from(*self), width)?;
        (span.last() <= u32::from(u16::MAX)).then_some(span)
    }
}
#[cfg(feature = "w65c816")]
impl ImageAddress for w65c816::CodeLocation {
    fn instruction_bytes(&self, width: u32) -> Option<ByteSpan> {
        self.program_counter().instruction_bytes(width)?;
        ByteSpan::new(self.to_u32(), width)
    }
}
#[cfg(feature = "m68000-core")]
impl ImageAddress for m68000::CodeLocation {
    fn instruction_bytes(&self, width: u32) -> Option<ByteSpan> {
        let span = ByteSpan::new(self.logical_address(), width)?;
        (m68000::CodeLocation::new(span.last()).bus_address() >= self.bus_address()).then_some(span)
    }
}

/// A caller-protected image range, possibly containing writable data.
#[derive(Debug, Clone, Copy)]
pub struct ImageRegion<'a> {
    /// Protect every byte in this range against writes.
    pub bytes: ByteSpan,
    /// Each exception must be inside this region and disjoint from all
    /// instructions and literals. One exception must cover the entire
    /// write. Every overlapping region and the ordinary policy still apply.
    pub exceptions: &'a [ByteSpan],
}

/// Identity of the image bytes that would be overwritten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImagePart {
    /// Instruction index in the original inventory.
    Instruction(usize),
    /// Address of a supplied four-byte word.
    Literal(u32),
    /// Index in the additional region list.
    Region(usize),
}

impl std::fmt::Display for ImagePart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Instruction(i) => write!(f, "instruction {i}"),
            Self::Literal(word) => write!(f, "literal {word:#010x}"),
            Self::Region(i) => write!(f, "region {i}"),
        }
    }
}

/// Failure to establish the image assumptions and memory permissions.
#[derive(Debug, thiserror::Error)]
pub enum ImageError<E: std::error::Error + 'static> {
    /// Invalid code, literal, register or control flow.
    #[error(transparent)]
    Analysis(#[from] AnalysisError<E>),
    /// Distinct instruction encodings share storage.
    #[error(transparent)]
    Overlap(#[from] bounds::Error),
    /// A writable exception escapes its region or overlaps fixed bytes.
    #[error("invalid exception {exception} in image region {region}")]
    Exception {
        /// Original region index.
        region: usize,
        /// Index in this region's exceptions.
        exception: usize,
    },
    /// Ordinary memory access or permission failure.
    #[error(transparent)]
    Memory(#[from] Violation),
    /// A permitted store could change the supplied image.
    #[error("input {input}, operand {operand} writes {part} at {address:#010x}")]
    Write {
        /// Store index in the supplied code.
        input: usize,
        /// Memory operand index.
        operand: usize,
        /// Overlapping image item.
        part: ImagePart,
        /// First overlapping address in that item.
        address: u32,
    },
}

/// Typed code and optional protected data for independent entry analyses.
/// Each analysis checks the accesses reachable from its declared start.
/// The caller supplies the mappings and accounts for external effects.
pub struct Image<'a, S: MemoryProfile> {
    code: &'a [(S::CodeLocation, S::Instruction)],
    literals: &'a [(u32, [u8; 4])],
    regions: &'a [ImageRegion<'a>],
}

/// Validated instructions, immutable words and region boundaries shared by
/// all checks on the same inventory. Obtain one with [Image::prepare].
/// Preparation alone checks neither installed bytes nor reachable accesses.
pub struct PreparedImage<'a, S: MemoryProfile> {
    code: &'a [(S::CodeLocation, S::Instruction)],
    regions: &'a [ImageRegion<'a>],
    pool: BTreeMap<u32, [u8; 4]>,
    // Instruction encodings in input order, without gaps or literal data.
    encoded: Vec<u8>,
    // One span per instruction followed by one per literal in address order.
    spans: Vec<ByteSpan>,
    order: Vec<usize>,
}

impl<S: MemoryProfile> std::fmt::Debug for PreparedImage<'_, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedImage")
            .field("profile", &S::PROFILE_ID)
            .field("instructions", &self.code.len())
            .field("literals", &self.pool.len())
            .field("regions", &self.regions)
            .finish_non_exhaustive()
    }
}

impl<'a, S: MemoryProfile> Image<'a, S> {
    /// Protect the entire typed inventory, including unreachable inputs.
    pub fn new(code: &'a [(S::CodeLocation, S::Instruction)]) -> Self {
        Self {
            code,
            literals: &[],
            regions: &[],
        }
    }

    /// Supply additional protected image ranges and any writable parts.
    #[must_use]
    pub fn with_regions(mut self, regions: &'a [ImageRegion<'a>]) -> Self {
        self.regions = regions;
        self
    }
}

impl<'a, S: MemoryProfile<CodeLocation = u32>> Image<'a, S> {
    /// Bind and protect aligned, immutable image words in CPU byte order.
    /// Each supplied word is protected, including unused words.
    #[must_use]
    pub fn with_literals(mut self, literals: &'a [(u32, [u8; 4])]) -> Self {
        self.literals = literals;
        self
    }
}

// Register analysis without write protection can discard the encodings.
pub(crate) fn validate_image<S: RegisterProfile>(
    code: &[(S::CodeLocation, S::Instruction)],
    words: &[(u32, [u8; 4])],
    instruction: impl FnMut(ByteSpan, &[u8]),
) -> Result<BTreeMap<u32, [u8; 4]>, AnalysisError<S::SemanticError>>
where
    S::CodeLocation: ImageAddress,
{
    validate_projected::<S>(code, words, ImageAddress::instruction_bytes, instruction)
}

// A descriptor can change the linear position of every instruction.
// Preserve the original typed PC for encoding and flow in both cases.
fn validate_projected<S: RegisterProfile>(
    code: &[(S::CodeLocation, S::Instruction)],
    words: &[(u32, [u8; 4])],
    project: impl Fn(&S::CodeLocation, u32) -> Option<ByteSpan>,
    mut instruction: impl FnMut(ByteSpan, &[u8]),
) -> Result<BTreeMap<u32, [u8; 4]>, AnalysisError<S::SemanticError>> {
    let mut pool = BTreeMap::new();
    for &(at, bytes) in words {
        if !at.is_multiple_of(4) || (at | 3) > S::MAX_IMAGE_BYTE || pool.insert(at, bytes).is_some()
        {
            return Err(AnalysisError::Literal(at));
        }
    }
    for (index, (pc, ins)) in code.iter().enumerate() {
        S::with_instruction_bytes(ins, pc, |bytes| {
            let span = u32::try_from(bytes.len())
                .ok()
                .filter(|&n| n != 0)
                .and_then(|n| project(pc, n))
                .filter(|s| s.last() <= S::MAX_IMAGE_BYTE)
                .filter(|s| (s.last() - s.first()) as usize == bytes.len() - 1)
                .ok_or(AnalysisError::Encoding(index))?;
            if let Some((&at, _)) = pool.range((span.first() & !3)..=span.last()).next() {
                return Err(AnalysisError::Literal(at));
            }
            instruction(span, bytes);
            Ok(())
        })
        .map_err(|_| AnalysisError::Encoding(index))??;
    }
    Ok(pool)
}
impl<'a, S: MemoryProfile> Image<'a, S>
where
    S::CodeLocation: ImageAddress + Hash,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    /// Analyze this inventory once and reject any possible write to its
    /// code, literals or protected regions. Return the graph only after
    /// every reachable operand passes [Policy] and the image checks.
    pub fn verify(
        &self,
        entry: S::AnalysisPoint,
        locations: &[S::Location],
        inputs: &[(S::Location, u32)],
        policy: &Policy<'_>,
    ) -> Result<RegisterAnalysis<S>, ImageError<S::SemanticError>> {
        self.prepare()?.verify(entry, locations, inputs, policy)
    }

    /// Validate and retain the full inventory, including unreachable code
    /// and unused words. Use [PreparedImage::check_output] to compare it to
    /// a supplied output and [PreparedImage::verify] to check an entry.
    pub fn prepare(&self) -> Result<PreparedImage<'a, S>, ImageError<S::SemanticError>> {
        self.prepare_with(ImageAddress::instruction_bytes)
    }
}

impl<'a, S: MemoryProfile> Image<'a, S> {
    fn prepare_with(
        &self,
        project: impl Fn(&S::CodeLocation, u32) -> Option<ByteSpan>,
    ) -> Result<PreparedImage<'a, S>, ImageError<S::SemanticError>> {
        let mut spans = Vec::with_capacity(self.code.len() + self.literals.len());
        let mut encoded = Vec::new();
        let pool = validate_projected::<S>(self.code, self.literals, project, |span, bytes| {
            spans.push(span);
            encoded.extend_from_slice(bytes);
        })?;
        spans.extend(
            pool.keys()
                .map(|&addr| ByteSpan::new(addr, 4).expect("aligned literal")),
        );
        let order = bounds::disjoint_order(&spans)?;
        let image = PreparedImage {
            code: self.code,
            regions: self.regions,
            pool,
            encoded,
            spans,
            order,
        };
        for (region, r) in self.regions.iter().enumerate() {
            for (exception, &allowed) in r.exceptions.iter().enumerate() {
                if !r.bytes.contains(allowed) || image.fixed(allowed).is_some() {
                    return Err(ImageError::Exception { region, exception });
                }
            }
        }
        Ok(image)
    }
}

impl<S: MemoryProfile> PreparedImage<'_, S> {
    fn part(&self, index: usize) -> ImagePart {
        if index < self.code.len() {
            ImagePart::Instruction(index)
        } else {
            ImagePart::Literal(self.spans[index].first())
        }
    }

    fn fixed(&self, bytes: ByteSpan) -> Option<(ImagePart, u32)> {
        // All fixed spans are disjoint, so both ends are monotone.
        let pos = self
            .order
            .partition_point(|&i| self.spans[i].last() < bytes.first());
        let &i = self.order.get(pos)?;
        let span = self.spans[i];
        span.overlaps(bytes)
            .then(|| (self.part(i), span.first().max(bytes.first())))
    }
}

impl<S: MemoryProfile> PreparedImage<'_, S>
where
    S::CodeLocation: Hash,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    /// Check one independent entry in logical byte space. All supplied code
    /// and words remain protected, including inputs outside this graph.
    pub fn verify(
        &self,
        entry: S::AnalysisPoint,
        locations: &[S::Location],
        inputs: &[(S::Location, u32)],
        policy: &Policy<'_>,
    ) -> Result<RegisterAnalysis<S>, ImageError<S::SemanticError>> {
        self.verify_with(entry, locations, inputs, policy, |_, _, _| Ok(()))
    }

    fn verify_with<E>(
        &self,
        entry: S::AnalysisPoint,
        locations: &[S::Location],
        inputs: &[(S::Location, u32)],
        policy: &Policy<'_>,
        check: impl Fn(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<RegisterAnalysis<S>, E>
    where
        E: From<ImageError<S::SemanticError>> + From<Violation>,
    {
        let facts = self.analyze_entry(entry, locations, inputs)?;
        facts.verify_memory_with(policy, self.protect_writes(check))?;
        Ok(facts)
    }

    fn analyze_entry(
        &self,
        entry: S::AnalysisPoint,
        locations: &[S::Location],
        inputs: &[(S::Location, u32)],
    ) -> Result<RegisterAnalysis<S>, ImageError<S::SemanticError>> {
        RegisterAnalysis::<S>::analyze_with_pool(self.code, entry, locations, inputs, &self.pool)
            .map_err(ImageError::Analysis)
    }

    // A whole operand must pass the logical image check before any
    // storage projection, including for a guarded or repeated operation.
    fn protect_writes<E: From<ImageError<S::SemanticError>>>(
        &self,
        check: impl Fn(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> impl Fn(usize, usize, ByteSpan) -> Result<(), E> {
        move |input, operand, bytes| {
            self.check_write(input, operand, bytes)?;
            check(input, operand, bytes)
        }
    }

    fn check_write(
        &self,
        input: usize,
        operand: usize,
        bytes: ByteSpan,
    ) -> Result<(), ImageError<S::SemanticError>> {
        let write = |part, address| ImageError::Write {
            input,
            operand,
            part,
            address,
        };
        if let Some((part, address)) = self.fixed(bytes) {
            return Err(write(part, address));
        }
        for (i, r) in self.regions.iter().enumerate() {
            if r.bytes.overlaps(bytes) && !r.exceptions.iter().any(|e| e.contains(bytes)) {
                return Err(write(
                    ImagePart::Region(i),
                    r.bytes.first().max(bytes.first()),
                ));
            }
        }
        Ok(())
    }
}
