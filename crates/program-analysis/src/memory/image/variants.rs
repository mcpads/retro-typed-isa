//! Only the per-entry memory analysis varies. The same exit, coverage and
//! pending-result checks apply to every structural graph in either case.
use super::{
    EntryErrors, EntryReport, ImageAddress, ImageContract, ImageEntry, ImageError, MappedError,
    MappedImage, Policy, PreparedImage, completion::Checked,
};
#[cfg(any(feature = "z80-core", feature = "w65c816"))]
use crate::memory::block::{GuardedRepeatAnalysis, RepeatAnalysis, RepeatProfile};
use crate::{RegisterAnalysis, guarded::GuardedProfile};
use std::hash::Hash;
use typed_isa_core::LocatedPoint;

macro_rules! variant {
    ($profile:ident, $analysis:ident, $one:ident, $entries:ident, $complete:ident, $desc:literal) => {
        impl<S: $profile> PreparedImage<'_, S>
        where
            S::CodeLocation: Hash,
            S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
        {
            #[doc = $desc]
            /// Check every independent start in declaration order. Return
            /// every failed index, or one result for each declared entry.
            pub fn $entries(
                &self,
                entries: &[ImageEntry<'_, S>],
                policy: &Policy<'_>,
            ) -> Result<EntryReport<S, $analysis<S>>, EntryErrors<ImageError<S::SemanticError>>>
            {
                EntryReport::check(self.code.len(), entries, |_, e| {
                    self.$one(e.point.clone(), e.locations, e.inputs, policy)
                })
            }

            #[doc = $desc]
            /// Also apply [Self::verify_complete] coverage, pending-result and
            /// exit requirements to the original structural graphs.
            pub fn $complete(
                &self,
                entries: &[ImageEntry<'_, S>],
                policy: &Policy<'_>,
                contract: &ImageContract<'_, S>,
            ) -> Checked<S, ImageError<S::SemanticError>, $analysis<S>>
            where
                S::CodeLocation: ImageAddress,
            {
                self.$entries(entries, policy)?
                    .complete(contract, |byte| self.fixed(byte).is_none())
            }
        }

        impl<S: $profile> MappedImage<'_, S>
        where
            S::CodeLocation: Hash,
            S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
        {
            #[doc = $desc]
            /// Apply the bound permissions and storage checks independently to
            /// each start. Preserve the declaration order on success and failure.
            pub fn $entries(
                &self,
                entries: &[ImageEntry<'_, S>],
            ) -> Result<EntryReport<S, $analysis<S>>, EntryErrors<MappedError<S::SemanticError>>>
            {
                EntryReport::check(self.image.code.len(), entries, |_, e| {
                    self.$one(e.point.clone(), e.locations, e.inputs)
                })
            }

            #[doc = $desc]
            /// Also require [Self::verify_complete] on the structural graphs,
            /// including the storage check at every direct external destination.
            pub fn $complete(
                &self,
                entries: &[ImageEntry<'_, S>],
                contract: &ImageContract<'_, S>,
            ) -> Checked<S, MappedError<S::SemanticError>, $analysis<S>>
            where
                S::CodeLocation: ImageAddress,
            {
                self.$entries(entries)?
                    .complete(contract, |byte| self.external(byte))
            }
        }
    };
}

variant!(
    GuardedProfile,
    RegisterAnalysis,
    verify_guarded,
    verify_guarded_entries,
    verify_guarded_complete,
    "Check memory on every executing alternative. Results retain their structural graph."
);
#[cfg(any(feature = "z80-core", feature = "w65c816"))]
variant!(
    RepeatProfile,
    RepeatAnalysis,
    verify_repeats,
    verify_repeat_entries,
    verify_repeat_complete,
    "Check whole repeats and all their continuations. Results retain the block summaries."
);

#[cfg(any(feature = "z80-core", feature = "w65c816"))]
variant!(
    RepeatProfile,
    GuardedRepeatAnalysis,
    verify_guarded_repeats,
    verify_guarded_repeat_entries,
    verify_guarded_repeat_complete,
    "Check whole repeats and continuations under each possible flag assignment."
);
