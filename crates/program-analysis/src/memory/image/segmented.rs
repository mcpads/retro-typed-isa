//! Project 80386 instruction and data offsets through the same snapshot.
//! A bare selector:offset never supplies its own segment base.
use super::{
    Image, ImageError, MappedError, MappedImage, MemoryProfile, OutputError, Policy, PreparedImage,
    RegisterAnalysis, StorageError, StorageWindow,
};
use crate::memory::i386::Segments;
use ::i386::{AnalysisPoint, I386Profile, Location};

/// A complete 80386 inventory in linear byte coordinates. Creation checks
/// CS and all encoded spans. Every entry check uses these same descriptors.
#[derive(Debug)]
pub struct SegmentedImage<'a, S: MemoryProfile> {
    image: PreparedImage<'a, S>,
    segments: Segments,
}

/// A [SegmentedImage] with a fixed map from linear to backing bytes.
#[derive(Debug)]
pub struct MappedSegmentedImage<'a, S: MemoryProfile> {
    mapped: MappedImage<'a, S>,
    segments: Segments,
}

impl<'a, S> Image<'a, S>
where
    S: I386Profile + MemoryProfile<Location = Location, AnalysisPoint = AnalysisPoint>,
{
    /// Check the complete code inventory with explicit cached descriptors.
    /// Regions, permissions and storage windows all use linear addresses.
    /// The caller establishes the descriptor contents, access rights and
    /// normal execution. No real-mode formula or flat mapping is assumed.
    #[doc = concat!("\n# Checking an FS-relative store\n\n```rust\n",
        include_str!("../../../examples/checked_i386_memory.rs"), "\n```")]
    pub fn prepare_i386(
        &self,
        segments: Segments,
    ) -> Result<SegmentedImage<'a, S>, ImageError<S::SemanticError>> {
        let image = self.prepare_with(|pc, n| segments.instruction_bytes::<S>(*pc, n).ok())?;
        Ok(SegmentedImage { image, segments })
    }
}

impl<S> SegmentedImage<'_, S>
where
    S: I386Profile + MemoryProfile<Location = Location, AnalysisPoint = AnalysisPoint>,
{
    /// Compare the installed bytes with every encoding, including unreachable
    /// code. The supplied function maps linear byte addresses to file offsets.
    pub fn check_output(
        &self,
        output: &[u8],
        offset: impl Fn(u32) -> Option<usize>,
    ) -> Result<(), OutputError> {
        self.image.check_output(output, offset)
    }

    /// Verify reachable data accesses and protect every instruction and
    /// declared region. Use [Self::map_storage] for aliases of linear bytes.
    pub fn verify(
        &self,
        entry: AnalysisPoint,
        locations: &[Location],
        inputs: &[(Location, u32)],
        policy: &Policy<'_>,
    ) -> Result<RegisterAnalysis<S>, ImageError<S::SemanticError>> {
        let facts = self.image.analyze_entry(entry, locations, inputs)?;
        self.segments.verify_memory_with(
            &facts,
            policy,
            self.image.protect_writes::<ImageError<_>>(|_, _, _| Ok(())),
        )?;
        Ok(facts)
    }

    /// Bind a stable mapping. Reject any mapping change in the inventory,
    /// including code unreachable from a subsequent entry.
    pub fn map_storage<'a>(
        &'a self,
        windows: &[StorageWindow],
        policy: &Policy<'a>,
    ) -> Result<MappedSegmentedImage<'a, S>, StorageError> {
        Ok(MappedSegmentedImage {
            mapped: self.image.map_storage(windows, policy)?,
            segments: self.segments,
        })
    }
}

impl<S> MappedSegmentedImage<'_, S>
where
    S: I386Profile + MemoryProfile<Location = Location, AnalysisPoint = AnalysisPoint>,
{
    /// Verify the same entry and logical protections as [SegmentedImage::verify].
    /// Also reject any write whose backing bytes alias protected storage.
    pub fn verify(
        &self,
        entry: AnalysisPoint,
        locations: &[Location],
        inputs: &[(Location, u32)],
    ) -> Result<RegisterAnalysis<S>, MappedError<S::SemanticError>> {
        let image = self.mapped.image;
        let facts = image.analyze_entry(entry, locations, inputs)?;
        self.segments.verify_memory_with(
            &facts,
            &self.mapped.policy,
            image.protect_writes(|i, op, b| self.mapped.check_alias(i, op, b)),
        )?;
        Ok(facts)
    }
}
