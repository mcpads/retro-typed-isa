//! Rebind a proposal to caller-supplied code, entries, storage and exits.
use super::{
    ByteSpan, CompletionError, EntryReport, ImageAddress, ImageContract, ImageEntry, ImageError,
    MappedError, MappedImage, MemoryProfile, Policy, PreparedImage, RegisterAnalysis, Violation,
};
use crate::memory::CertificateError;
use std::{error::Error, hash::Hash};
use typed_isa_core::{LocatedPoint, StaticSemantics};

/// A supported graph certificate for the profile. Implementations are
/// sealed to the guarded and whole-repeat checkers.
pub trait ImageCertificate<S: MemoryProfile>: sealed::Check<S> {}
impl<S: MemoryProfile, T: sealed::Check<S>> ImageCertificate<S> for T {}

mod sealed {
    use super::*;
    pub trait Check<S: MemoryProfile> {
        fn verify<E: From<Violation>>(
            &self,
            base: &RegisterAnalysis<S>,
            policy: &Policy<'_>,
            write: impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
        ) -> Result<(), CertificateError<E>>
        where
            S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
            S::CodeLocation: Hash;
    }

    macro_rules! checker {
        (#[$enabled:meta] $profile:path, $cert:path) => {
            #[$enabled]
            impl<S: $profile> Check<S> for $cert {
                fn verify<E: From<Violation>>(
                    &self,
                    base: &RegisterAnalysis<S>,
                    policy: &Policy<'_>,
                    write: impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
                ) -> Result<(), CertificateError<E>>
                where
                    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
                    S::CodeLocation: Hash,
                {
                    self.check_with(base, policy, write)
                }
            }
        };
    }

    checker!(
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
            feature = "sh2-core",
            feature = "sh4-core",
            feature = "m68000-core",
            feature = "sm83-core",
            feature = "huc6280",
            feature = "rp2a03",
            feature = "w65c816",
            feature = "z80-core"
        ))]
        crate::guarded::GuardedProfile,
        crate::guarded::GuardedCertificate
    );
    checker!(
        #[cfg(any(feature = "z80-core", feature = "w65c816"))]
        crate::memory::block::RepeatProfile,
        crate::memory::block::RepeatCertificate
    );
    checker!(
        #[cfg(any(feature = "z80-core", feature = "w65c816"))]
        crate::memory::block::RepeatProfile,
        crate::memory::block::GuardedRepeatCertificate
    );
}

/// Failure of a certificate inventory or of a complete-image obligation.
#[derive(Debug, thiserror::Error)]
pub enum CertificateBatchError<E: Error + 'static, L> {
    /// Require exactly one proposal per independent entry, in entry order.
    #[error("{entries} entries but {certificates} certificates")]
    Count {
        /// Number of starts in the original contract.
        entries: usize,
        /// Number of submitted proposals.
        certificates: usize,
    },
    /// An individual proposal failed or a structural obligation is missing.
    #[error(transparent)]
    Complete(#[from] CompletionError<CertificateError<E>, L>),
}

pub(super) type One<S, E> = Result<RegisterAnalysis<S>, CertificateError<E>>;
pub(super) type Batch<S, E> =
    Result<EntryReport<S>, CertificateBatchError<E, <S as StaticSemantics>::Location>>;

pub(super) fn complete<S: MemoryProfile, C, E: Error + 'static>(
    count: usize,
    entries: &[ImageEntry<'_, S>],
    proposals: &[C],
    contract: &ImageContract<'_, S>,
    check: impl Fn(usize, &ImageEntry<'_, S>, &C) -> One<S, E>,
    external: impl Fn(ByteSpan) -> bool,
) -> Batch<S, E>
where
    S::CodeLocation: Hash + ImageAddress,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    if entries.len() != proposals.len() {
        return Err(CertificateBatchError::Count {
            entries: entries.len(),
            certificates: proposals.len(),
        });
    }
    let report = EntryReport::check(count, entries, |i, e| check(i, e, &proposals[i]))
        .map_err(CompletionError::Entries)?;
    Ok(report.complete(contract, external)?)
}

impl<S: MemoryProfile> PreparedImage<'_, S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    fn check_proposal<E: From<ImageError<S::SemanticError>> + From<Violation>>(
        &self,
        entry: &ImageEntry<'_, S>,
        cert: &impl ImageCertificate<S>,
        policy: &Policy<'_>,
        write: impl Fn(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> One<S, E> {
        let base = self
            .analyze_entry(entry.point.clone(), entry.locations, entry.inputs)
            .map_err(E::from)?;
        cert.verify(&base, policy, self.protect_writes(write))?;
        Ok(base)
    }

    /// Rebuild the ordinary graph and check the proposed arrivals, logical
    /// permissions and all writes against this image. No guarded or repeat
    /// solution is computed. Returns the structural analysis.
    pub fn check_certificate(
        &self,
        entry: &ImageEntry<'_, S>,
        cert: &impl ImageCertificate<S>,
        policy: &Policy<'_>,
    ) -> One<S, ImageError<S::SemanticError>> {
        self.check_proposal(entry, cert, policy, |_, _, _| Ok(()))
    }

    /// Require one checked proposal per start and all coverage, readiness
    /// and boundary obligations of [Self::verify_complete].
    pub fn check_certified_complete(
        &self,
        entries: &[ImageEntry<'_, S>],
        certificates: &[impl ImageCertificate<S>],
        policy: &Policy<'_>,
        contract: &ImageContract<'_, S>,
    ) -> Batch<S, ImageError<S::SemanticError>>
    where
        S::CodeLocation: ImageAddress,
    {
        complete(
            self.code.len(),
            entries,
            certificates,
            contract,
            |_, e, c| self.check_certificate(e, c, policy),
            |byte| self.fixed(byte).is_none(),
        )
    }
}

impl<S: MemoryProfile> MappedImage<'_, S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Apply [PreparedImage::check_certificate] under the bound policy
    /// and storage map. Include aliases of all protected bytes.
    pub fn check_certificate(
        &self,
        entry: &ImageEntry<'_, S>,
        cert: &impl ImageCertificate<S>,
    ) -> One<S, MappedError<S::SemanticError>> {
        self.image
            .check_proposal(entry, cert, &self.policy, |input, operand, bytes| {
                self.check_alias(input, operand, bytes)
            })
    }
    /// As [PreparedImage::check_certified_complete], including mapped
    /// write protections and the storage of each direct external target.
    pub fn check_certified_complete(
        &self,
        entries: &[ImageEntry<'_, S>],
        certificates: &[impl ImageCertificate<S>],
        contract: &ImageContract<'_, S>,
    ) -> Batch<S, MappedError<S::SemanticError>>
    where
        S::CodeLocation: ImageAddress,
    {
        complete(
            self.image.code.len(),
            entries,
            certificates,
            contract,
            |_, e, c| self.check_certificate(e, c),
            |byte| self.external(byte),
        )
    }
}
