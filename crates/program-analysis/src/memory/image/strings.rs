//! Apply the same fixed bus-byte inventory, storage map and structural
//! completion checks to all string and ordinary memory operands.
use super::{
    ByteSpan, EntryErrors, EntryReport, ImageContract, ImageEntry, ImageError, MappedError,
    MappedImage, Policy, PreparedImage, Violation, completion::Checked,
};
use crate::memory::strings::{Direction, StringAnalysis, StringProfile};
use v30::{AnalysisPoint, Location};

mod certificates;

type StringEntries<S, E> = Result<EntryReport<S, StringAnalysis<S>>, EntryErrors<E>>;

// Keep the direction with its own declaration. Only copy the descriptors
// needed by the common entry checker, never their register slices.
fn starts<'a, S: StringProfile>(
    entries: &[(ImageEntry<'a, S>, Option<Direction>)],
) -> Vec<ImageEntry<'a, S>> {
    entries
        .iter()
        .map(|(e, _)| ImageEntry {
            point: e.point,
            locations: e.locations,
            inputs: e.inputs,
        })
        .collect()
}

fn check_entries<S: StringProfile, E>(
    count: usize,
    entries: &[(ImageEntry<'_, S>, Option<Direction>)],
    verify: impl Fn(&ImageEntry<'_, S>, Option<Direction>) -> Result<StringAnalysis<S>, E>,
) -> StringEntries<S, E> {
    EntryReport::check(count, &starts(entries), |i, e| verify(e, entries[i].1))
}

impl<S: StringProfile> PreparedImage<'_, S> {
    /// Apply 20-bit bus permissions to all possible string events and
    /// ordinary accesses. Protect the full inventory, including code not
    /// reached from this entry. Unknown DF includes both directions.
    #[doc = concat!("\n# A store reached after an early stop\n\n```rust\n",
        include_str!("../../../examples/checked_v30_string_graph.rs"), "\n```")]
    pub fn verify_strings(
        &self,
        entry: AnalysisPoint,
        locations: &[Location],
        inputs: &[(Location, u32)],
        direction: Option<Direction>,
        policy: &Policy<'_>,
    ) -> Result<StringAnalysis<S>, ImageError<S::SemanticError>> {
        self.verify_strings_with(
            entry,
            locations,
            inputs,
            direction,
            policy,
            |_, _, _| Ok(()),
        )
    }

    fn verify_strings_with<E>(
        &self,
        entry: AnalysisPoint,
        locations: &[Location],
        inputs: &[(Location, u32)],
        direction: Option<Direction>,
        policy: &Policy<'_>,
        check: impl Fn(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<StringAnalysis<S>, E>
    where
        E: From<ImageError<S::SemanticError>> + From<Violation>,
    {
        let analysis = self
            .analyze_entry(entry, locations, inputs)?
            .with_strings(direction)?;
        analysis.verify_with(policy, self.protect_writes(check))?;
        Ok(analysis)
    }

    /// Verify each independent start and its declared direction. Return
    /// all failed indices, or all analyses in declaration order.
    pub fn verify_string_entries(
        &self,
        entries: &[(ImageEntry<'_, S>, Option<Direction>)],
        policy: &Policy<'_>,
    ) -> StringEntries<S, ImageError<S::SemanticError>> {
        check_entries(self.code.len(), entries, |e, dir| {
            self.verify_strings(e.point, e.locations, e.inputs, dir, policy)
        })
    }

    /// Also require inventory coverage and explicit exits on the original
    /// structural graphs, as in [Self::verify_complete].
    pub fn verify_string_complete(
        &self,
        entries: &[(ImageEntry<'_, S>, Option<Direction>)],
        policy: &Policy<'_>,
        contract: &ImageContract<'_, S>,
    ) -> Checked<S, ImageError<S::SemanticError>, StringAnalysis<S>> {
        self.verify_string_entries(entries, policy)?
            .complete(contract, |byte| self.fixed(byte).is_none())
    }
}

impl<S: StringProfile> MappedImage<'_, S> {
    /// As [PreparedImage::verify_strings] with the bound policy and fixed
    /// storage map. All written bytes must map and avoid protected aliases.
    /// Read permissions use the 20-bit bus coordinates.
    pub fn verify_strings(
        &self,
        entry: AnalysisPoint,
        locations: &[Location],
        inputs: &[(Location, u32)],
        direction: Option<Direction>,
    ) -> Result<StringAnalysis<S>, MappedError<S::SemanticError>> {
        self.image.verify_strings_with(
            entry,
            locations,
            inputs,
            direction,
            &self.policy,
            |input, operand, bytes| self.check_alias(input, operand, bytes),
        )
    }

    /// Check each entry and direction under the bound policy and storage map.
    pub fn verify_string_entries(
        &self,
        entries: &[(ImageEntry<'_, S>, Option<Direction>)],
    ) -> StringEntries<S, MappedError<S::SemanticError>> {
        check_entries(self.image.code.len(), entries, |e, dir| {
            self.verify_strings(e.point, e.locations, e.inputs, dir)
        })
    }

    /// Also require [Self::verify_complete] on the original structural
    /// graphs, including storage checks for direct external destinations.
    pub fn verify_string_complete(
        &self,
        entries: &[(ImageEntry<'_, S>, Option<Direction>)],
        contract: &ImageContract<'_, S>,
    ) -> Checked<S, MappedError<S::SemanticError>, StringAnalysis<S>> {
        self.verify_string_entries(entries)?
            .complete(contract, |byte| self.external(byte))
    }
}
