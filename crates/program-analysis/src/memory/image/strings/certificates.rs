//! The caller owns the entry direction independently of the proposal.
use super::super::certificates::{Batch, One, complete};
use super::{
    ByteSpan, Direction, ImageContract, ImageEntry, ImageError, MappedError, MappedImage, Policy,
    PreparedImage, StringProfile, Violation, starts,
};
use crate::memory::strings::StringCertificate;

impl<S: StringProfile> PreparedImage<'_, S> {
    fn check_string_with<E: From<ImageError<S::SemanticError>> + From<Violation>>(
        &self,
        entry: &ImageEntry<'_, S>,
        direction: Option<Direction>,
        cert: &StringCertificate,
        policy: &Policy<'_>,
        write: impl Fn(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> One<S, E> {
        let base = self
            .analyze_entry(entry.point, entry.locations, entry.inputs)
            .map_err(E::from)?;
        cert.check_with(&base, direction, policy, self.protect_writes(write))?;
        Ok(base)
    }

    /// Rebuild the ordinary graph and check all proposed arrivals, bus
    /// permissions and writes against this image. An unknown initial DF
    /// requires both directions. Returns the structural analysis.
    pub fn check_string_certificate(
        &self,
        entry: &ImageEntry<'_, S>,
        direction: Option<Direction>,
        cert: &StringCertificate,
        policy: &Policy<'_>,
    ) -> One<S, ImageError<S::SemanticError>> {
        self.check_string_with(entry, direction, cert, policy, |_, _, _| Ok(()))
    }

    /// Check one proposal per entry in order and the full structural
    /// contract of [Self::verify_string_complete].
    pub fn check_string_certified_complete(
        &self,
        entries: &[(ImageEntry<'_, S>, Option<Direction>)],
        certificates: &[StringCertificate],
        policy: &Policy<'_>,
        contract: &ImageContract<'_, S>,
    ) -> Batch<S, ImageError<S::SemanticError>> {
        complete(
            self.code.len(),
            &starts(entries),
            certificates,
            contract,
            |i, e, c| self.check_string_certificate(e, entries[i].1, c, policy),
            |byte| self.fixed(byte).is_none(),
        )
    }
}

impl<S: StringProfile> MappedImage<'_, S> {
    /// As [PreparedImage::check_string_certificate], with this policy
    /// and storage map, including aliases of protected bytes.
    pub fn check_string_certificate(
        &self,
        entry: &ImageEntry<'_, S>,
        direction: Option<Direction>,
        cert: &StringCertificate,
    ) -> One<S, MappedError<S::SemanticError>> {
        self.image.check_string_with(
            entry,
            direction,
            cert,
            &self.policy,
            |input, operand, bytes| self.check_alias(input, operand, bytes),
        )
    }

    /// As [PreparedImage::check_string_certified_complete], including
    /// mapped writes and the storage of direct external destinations.
    pub fn check_string_certified_complete(
        &self,
        entries: &[(ImageEntry<'_, S>, Option<Direction>)],
        certificates: &[StringCertificate],
        contract: &ImageContract<'_, S>,
    ) -> Batch<S, MappedError<S::SemanticError>> {
        complete(
            self.image.code.len(),
            &starts(entries),
            certificates,
            contract,
            |i, e, c| self.check_string_certificate(e, entries[i].1, c),
            |byte| self.external(byte),
        )
    }
}
