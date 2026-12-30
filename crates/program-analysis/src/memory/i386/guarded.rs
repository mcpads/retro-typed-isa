//! Validate the fixed descriptor contract on the structural graph.
//! Only data resolution uses the refined alternatives.
use super::{Error, Operand, Policy, Segments, Violation, operands};
use crate::{
    ByteSpan, RegisterAnalysis,
    guarded::{GuardedAnalysis, GuardedCertificate, GuardedProfile, memory::Resolve},
    memory::CertificateError,
};
use ::i386::{AnalysisPoint, I386Profile, Location};

#[derive(Clone, Copy)]
struct Checked<'a>(&'a Segments);

impl<S> Resolve<S> for Checked<'_>
where
    S: I386Profile + GuardedProfile<AnalysisPoint = AnalysisPoint, Location = Location>,
{
    fn operands<'a>(
        self,
        base: &'a RegisterAnalysis<S>,
        index: usize,
        read: impl Fn(&Location) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, Location>>> {
        operands::inventory(base, index, Some(self.0), read)
    }
}

impl Segments {
    /// Linear operands for every executing alternative of one graph point.
    /// Validate all structural instruction contexts, including untaken arms.
    /// An empty outer list means there is no executing path to this point.
    pub fn guarded_operands<'a, S>(
        &self,
        analysis: &'a GuardedAnalysis<'_, S>,
        index: usize,
    ) -> Result<Vec<Vec<Operand<'a, Location>>>, Error>
    where
        S: I386Profile + GuardedProfile<AnalysisPoint = AnalysisPoint, Location = Location>,
    {
        self.validate(analysis.base)?;
        analysis
            .cases_in(index, Checked(self))
            .ok_or(Error::Instruction)
    }

    /// Require permission for every possible access under these descriptors.
    /// Use a segmented image to include code and alias protection.
    pub fn verify_guarded_memory<S>(
        &self,
        analysis: &GuardedAnalysis<'_, S>,
        policy: &Policy<'_>,
    ) -> Result<(), Violation>
    where
        S: I386Profile + GuardedProfile<AnalysisPoint = AnalysisPoint, Location = Location>,
    {
        self.verify_guarded_with(analysis, policy, |_, _, _| Ok(()))
    }

    pub(crate) fn verify_guarded_with<S, E: From<Violation>>(
        &self,
        analysis: &GuardedAnalysis<'_, S>,
        policy: &Policy<'_>,
        write: impl Fn(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<(), E>
    where
        S: I386Profile + GuardedProfile<AnalysisPoint = AnalysisPoint, Location = Location>,
    {
        self.check(analysis.base)
            .map_err(|(input, _)| Violation::Missing { input })?;
        analysis.verify_in(Checked(self), policy, write)
    }

    /// Check the proposed arrivals and resolve their operands independently
    /// under this snapshot, without running the guarded solver.
    pub fn check_guarded_certificate<S>(
        &self,
        base: &RegisterAnalysis<S>,
        cert: &GuardedCertificate,
        policy: &Policy<'_>,
    ) -> Result<(), CertificateError>
    where
        S: I386Profile + GuardedProfile<AnalysisPoint = AnalysisPoint, Location = Location>,
    {
        self.check_guarded_with(base, cert, policy, |_, _, _| Ok(()))
    }

    pub(crate) fn check_guarded_with<S, E: From<Violation>>(
        &self,
        base: &RegisterAnalysis<S>,
        cert: &GuardedCertificate,
        policy: &Policy<'_>,
        write: impl Fn(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<(), CertificateError<E>>
    where
        S: I386Profile + GuardedProfile<AnalysisPoint = AnalysisPoint, Location = Location>,
    {
        self.check(base)
            .map_err(|(input, _)| E::from(Violation::Missing { input }))?;
        cert.check_in(base, Checked(self), policy, write)
    }
}
