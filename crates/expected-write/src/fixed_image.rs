use crate::{
    ExpectedWrite, ImageRegion, RegionKind, TypedSource, TypedSources, WriteIntent, WritePlan,
    WritePlanError as Error, WriteSite,
};
use std::ops::Range;
use typed_isa_core::TypedIsa;

/// One immutable-input plan with a dedicated region per write and a private
/// registry of placed typed sources. Use [`WritePlan`] directly for resizing
/// or layouts with several writes sharing an independently declared region.
#[derive(Default)]
pub struct FixedImagePlan {
    plan: WritePlan,
    sources: TypedSources,
    retained: Vec<(usize, Vec<u8>)>,
}

impl FixedImagePlan {
    /// Begin a plan that preserves the input length.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reserve a code site and pin the independent source. The mapping takes
    /// the instruction's architectural location and a byte index within it.
    /// The source ID is unique across all profiles in the plan.
    pub fn code<P: TypedIsa + 'static>(
        &mut self,
        site: WriteSite<'_>,
        source_id: &str,
        source: TypedSource<'_, P>,
        image_offset: impl Fn(&P::CodeLocation, usize) -> Option<usize>,
    ) -> Result<(), Error>
    where
        P::Instruction: Send + Sync,
        P::CodeLocation: Send + Sync,
    {
        site.check_size(source.bytes())?;
        let region = format!("{}-region", site.id);
        let write = self
            .sources
            .bind(&region, site, source_id, source, image_offset)?;
        self.add(region, write);
        Ok(())
    }

    /// Reserve an equal-length replacement of non-executable payload.
    pub fn data(&mut self, site: WriteSite<'_>, replacement: &[u8]) -> Result<(), Error> {
        self.write(site, replacement, WriteIntent::Data)
    }

    /// Reserve an equal-length replacement of structural metadata.
    pub fn metadata(&mut self, site: WriteSite<'_>, replacement: &[u8]) -> Result<(), Error> {
        self.write(site, replacement, WriteIntent::Metadata)
    }

    fn write(
        &mut self,
        site: WriteSite<'_>,
        bytes: &[u8],
        intent: WriteIntent,
    ) -> Result<(), Error> {
        site.check_size(bytes)?;
        let write = site.write(bytes, intent)?;
        self.add(format!("{}-region", site.id), write);
        Ok(())
    }

    fn add(&mut self, id: String, write: ExpectedWrite) {
        // WriteSite checks the complete extent before registration.
        self.plan.regions.push(ImageRegion {
            id,
            kind: write.intent.region_kind(),
            reason: write.purpose.clone(),
            range: write.offset..write.offset + write.replacement.len(),
        });
        self.plan.writes.push(write);
    }

    /// Exclude all writes from the given range, whatever the input contains.
    pub fn protect(&mut self, id: &str, reason: &str, range: Range<usize>) {
        self.plan.regions.push(ImageRegion {
            id: id.into(),
            reason: reason.into(),
            range,
            kind: RegionKind::Protected,
        });
    }

    /// Protect retained bytes and require their exact identity on input.
    pub fn protect_bytes(
        &mut self,
        id: &str,
        reason: &str,
        offset: usize,
        bytes: &[u8],
    ) -> Result<(), Error> {
        let end = offset
            .checked_add(bytes.len())
            .filter(|&end| end > offset)
            .ok_or_else(|| Error::ProtectedRegionOutsideOriginal { id: id.into() })?;
        self.retained.push((self.plan.regions.len(), bytes.into()));
        self.protect(id, reason, offset..end);
        Ok(())
    }

    fn check_retained(&self, input: &[u8]) -> Result<(), Error> {
        for (index, expected) in &self.retained {
            let region = &self.plan.regions[*index];
            let actual = input.get(region.range.clone()).ok_or_else(|| {
                Error::ProtectedRegionOutsideOriginal {
                    id: region.id.clone(),
                }
            })?;
            if actual != expected {
                return Err(Error::ProtectedOriginalMismatch {
                    id: region.id.clone(),
                    offset: region.range.start,
                });
            }
        }
        Ok(())
    }

    /// Check the whole plan against the input, apply it and audit every byte.
    pub fn apply(&self, input: &[u8]) -> Result<Vec<u8>, Error> {
        self.check_retained(input)?;
        self.plan.apply(input, Some(&self.sources))
    }

    /// Check an external output against the same input and all source bindings.
    pub fn audit(&self, input: &[u8], output: &[u8]) -> Result<(), Error> {
        self.check_retained(input)?;
        self.plan.audit(input, output, Some(&self.sources))
    }
}
