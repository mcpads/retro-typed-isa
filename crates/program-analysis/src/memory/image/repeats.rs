//! Use the same fixed bytes and storage projections for both repeat domains.
use super::{ByteSpan, ImageError, MappedError, MappedImage, Policy, PreparedImage, Violation};
use crate::memory::block::{GuardedRepeatAnalysis, RepeatAnalysis, RepeatProfile};
use std::hash::Hash;
use typed_isa_core::LocatedPoint;

macro_rules! repeat_check {
    ($method:ident, $check:ident, $build:ident, $analysis:ident, $description:literal) => {
        impl<S: RepeatProfile> PreparedImage<'_, S>
        where
            S::CodeLocation: Hash,
            S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
        {
            #[doc = $description]
            /// All inventory bytes stay protected, including unreachable code.
            pub fn $method(
                &self,
                entry: S::AnalysisPoint,
                locations: &[S::Location],
                inputs: &[(S::Location, u32)],
                policy: &Policy<'_>,
            ) -> Result<$analysis<S>, ImageError<S::SemanticError>> {
                self.$check(entry, locations, inputs, policy, |_, _, _| Ok(()))
            }

            fn $check<E>(
                &self,
                entry: S::AnalysisPoint,
                locations: &[S::Location],
                inputs: &[(S::Location, u32)],
                policy: &Policy<'_>,
                check: impl Fn(usize, usize, ByteSpan) -> Result<(), E>,
            ) -> Result<$analysis<S>, E>
            where
                E: From<ImageError<S::SemanticError>> + From<Violation>,
            {
                let facts = self.analyze_entry(entry, locations, inputs)?.$build()?;
                facts.verify_with(policy, self.protect_writes(check))?;
                Ok(facts)
            }
        }

        impl<S: RepeatProfile> MappedImage<'_, S>
        where
            S::CodeLocation: Hash,
            S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
        {
            #[doc = $description]
            /// Every write must be mapped and pass the alias checks. Read
            /// permissions are logical. Require [Self::first_dependency]
            /// separately to reason about read aliases.
            pub fn $method(
                &self,
                entry: S::AnalysisPoint,
                locations: &[S::Location],
                inputs: &[(S::Location, u32)],
            ) -> Result<$analysis<S>, MappedError<S::SemanticError>> {
                self.image.$check(
                    entry,
                    locations,
                    inputs,
                    &self.policy,
                    |input, operand, bytes| self.check_alias(input, operand, bytes),
                )
            }
        }
    };
}

repeat_check!(
    verify_repeats,
    verify_repeats_with,
    with_repeats,
    RepeatAnalysis,
    "Check whole transfers and all structural continuations."
);
repeat_check!(
    verify_guarded_repeats,
    verify_guarded_repeats_with,
    with_guarded_repeats,
    GuardedRepeatAnalysis,
    "Check whole transfers and their feasible continuations under each flag assignment."
);
