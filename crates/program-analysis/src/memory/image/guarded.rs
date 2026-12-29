//! Use the same image and storage obligations on the executing alternatives
//! of a guarded entry. Preserve the original graph for structural checks.
use super::{ByteSpan, ImageError, MappedError, MappedImage, Policy, PreparedImage, Violation};
use crate::{RegisterAnalysis, guarded::GuardedProfile};
use std::hash::Hash;
use typed_isa_core::LocatedPoint;

impl<S: GuardedProfile> PreparedImage<'_, S>
where
    S::CodeLocation: Hash,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    /// Check every executing memory alternative against the policy and
    /// entire inventory, including instructions outside this entry's graph.
    /// The returned analysis retains all structural edges and exits. Use
    /// [RegisterAnalysis::guarded] for its conditional values and accesses.
    pub fn verify_guarded(
        &self,
        entry: S::AnalysisPoint,
        locations: &[S::Location],
        inputs: &[(S::Location, u32)],
        policy: &Policy<'_>,
    ) -> Result<RegisterAnalysis<S>, ImageError<S::SemanticError>> {
        self.verify_guarded_with(entry, locations, inputs, policy, |_, _, _| Ok(()))
    }

    fn verify_guarded_with<E>(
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
        facts
            .guarded()
            .verify_memory_with(policy, self.protect_writes(check))?;
        Ok(facts)
    }
}

impl<S: GuardedProfile> MappedImage<'_, S>
where
    S::CodeLocation: Hash,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    /// Apply [PreparedImage::verify_guarded] with the bound policy and
    /// storage map. Every possible write must have a complete mapping
    /// disjoint from protected aliases. Data reads use logical permissions.
    pub fn verify_guarded(
        &self,
        entry: S::AnalysisPoint,
        locations: &[S::Location],
        inputs: &[(S::Location, u32)],
    ) -> Result<RegisterAnalysis<S>, MappedError<S::SemanticError>> {
        self.image.verify_guarded_with(
            entry,
            locations,
            inputs,
            &self.policy,
            |input, operand, bytes| self.check_alias(input, operand, bytes),
        )
    }
}
