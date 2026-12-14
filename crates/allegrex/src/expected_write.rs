use crate::{Allegrex, AssembledProgram, CodeLocation, format_instruction};
use expected_write::{
    DecodedInstruction as WritePlanInstruction, MachineCodeCheck, MachineCodeVerifier,
    MachineCodeVerifierError, ResolvedMachineCode, TypedSource,
};

/// An Allegrex Expected Write verifier backed by caller-supplied source resolution.
pub struct ExpectedWriteVerifier<ResolveSource> {
    resolve_source: ResolveSource,
}

impl<ResolveSource> ExpectedWriteVerifier<ResolveSource> {
    /// Construct a verifier from an external typed-source resolver.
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
) -> Result<TypedSource<'_, Allegrex>, MachineCodeVerifierError> {
    let source = TypedSource::<Allegrex>::from_spans(program.bytes(), program.instruction_spans())
        .with_formatter(format_instruction);
    let origin = CodeLocation::try_from(program.origin()).map_err(|_| {
        MachineCodeVerifierError::new("resolved Allegrex source origin exceeds 32 bits")
    })?;
    source.check_placement(0, |pc, byte| {
        let address = pc.checked_add(u32::try_from(byte).ok()?)?;
        usize::try_from(address.checked_sub(origin)?).ok()
    })?;
    Ok(source)
}

fn require_profile(check: &MachineCodeCheck<'_>) -> Result<(), MachineCodeVerifierError> {
    if check.provenance.isa_profile_id != <Allegrex as typed_isa_core::TypedIsa>::PROFILE_ID {
        return Err(MachineCodeVerifierError::new(format!(
            "ISA profile {} is not {}",
            check.provenance.isa_profile_id,
            <Allegrex as typed_isa_core::TypedIsa>::PROFILE_ID,
        )));
    }
    Ok(())
}
