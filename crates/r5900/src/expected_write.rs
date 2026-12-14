use crate::{AssembledProgram, CodeLocation, R5900, format_instruction};
use expected_write::{
    DecodedInstruction as WritePlanInstruction, MachineCodeCheck, MachineCodeVerifier,
    MachineCodeVerifierError, ResolvedMachineCode, TypedSource,
};

/// Expected Write machine-code verifier backed by the R5900 profile.
///
/// The resolver maps an external assembly-source identity to an independently
/// assembled program. Replacement bytes are decoded and re-encoded through the
/// same typed profile before the shared verifier admits the write.
pub struct ExpectedWriteVerifier<ResolveSource> {
    resolve_source: ResolveSource,
}

impl<ResolveSource> ExpectedWriteVerifier<ResolveSource> {
    /// Creates a verifier with the external assembly-source resolver.
    pub const fn new(resolve_source: ResolveSource) -> Self {
        Self { resolve_source }
    }
}

impl<ResolveSource> MachineCodeVerifier for ExpectedWriteVerifier<ResolveSource>
where
    ResolveSource: Fn(&str) -> Result<AssembledProgram, MachineCodeVerifierError> + Send + Sync,
{
    fn pin_source(
        &self,
        check: &MachineCodeCheck<'_>,
    ) -> Result<Option<Box<dyn ResolvedMachineCode + '_>>, MachineCodeVerifierError> {
        require_profile(check)?;
        let program = (self.resolve_source)(&check.provenance.assembly_source_id)?;
        Ok(Some(Box::new(program)))
    }
}

impl ResolvedMachineCode for AssembledProgram {
    fn assembled_bytes(&self) -> &[u8] {
        self.bytes()
    }

    fn decode(
        &self,
        replacement: &[u8],
    ) -> Result<Vec<WritePlanInstruction>, MachineCodeVerifierError> {
        typed_source(self)?.decode(replacement)
    }

    fn reassemble(
        &self,
        replacement: &[u8],
        instructions: &[WritePlanInstruction],
    ) -> Result<Vec<u8>, MachineCodeVerifierError> {
        typed_source(self)?.reassemble(replacement, instructions)
    }
}

fn typed_source(
    program: &AssembledProgram,
) -> Result<TypedSource<'_, R5900>, MachineCodeVerifierError> {
    let source = TypedSource::<R5900>::from_spans(program.bytes(), program.instruction_spans())
        .with_formatter(format_instruction);
    let origin = CodeLocation::try_from(program.origin()).map_err(|_| {
        MachineCodeVerifierError::new("resolved R5900 source origin exceeds 32 bits")
    })?;
    source.check_placement(0, |pc, byte| {
        let address = pc.checked_add(u32::try_from(byte).ok()?)?;
        usize::try_from(address.checked_sub(origin)?).ok()
    })?;
    Ok(source)
}

fn require_profile(check: &MachineCodeCheck<'_>) -> Result<(), MachineCodeVerifierError> {
    if check.provenance.isa_profile_id != <R5900 as typed_isa_core::TypedIsa>::PROFILE_ID {
        return Err(MachineCodeVerifierError::new(format!(
            "ISA profile {} is not {}",
            check.provenance.isa_profile_id,
            <R5900 as typed_isa_core::TypedIsa>::PROFILE_ID,
        )));
    }
    Ok(())
}
