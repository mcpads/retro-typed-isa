use expected_write::{
    DecodedInstruction as WritePlanInstruction, MachineCodeCheck, MachineCodeVerifier,
    MachineCodeVerifierError, ResolvedMachineCode, TypedSource,
};

use crate::{AssembledProgram, PROFILE_ID, V30Mz, format_instruction};

/// Expected Write adapter backed by a project-controlled typed-source resolver.
///
/// The resolver receives an `assembly_source_id` and must return the assembled
/// V30MZ program associated with that external identity. Replacement bytes are
/// independently decoded and reassembled by this adapter.
pub struct ExpectedWriteVerifier<ResolveSource> {
    resolve_source: ResolveSource,
}

impl<ResolveSource> ExpectedWriteVerifier<ResolveSource> {
    /// Construct a verifier from a project-controlled assembly-source resolver.
    pub fn new(resolve_source: ResolveSource) -> Self {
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
) -> Result<TypedSource<'_, V30Mz>, MachineCodeVerifierError> {
    let source = TypedSource::<V30Mz>::from_spans(program.bytes(), program.instruction_spans())
        .with_formatter(format_instruction);
    let origin = program.origin();
    source.check_placement(0, |pc, byte| {
        if pc.seg != origin.seg {
            return None;
        }
        let address = pc.off.checked_add(u16::try_from(byte).ok()?)?;
        Some(usize::from(address.checked_sub(origin.off)?))
    })?;
    Ok(source)
}

fn require_profile(check: &MachineCodeCheck<'_>) -> Result<(), MachineCodeVerifierError> {
    if check.provenance.isa_profile_id != PROFILE_ID {
        return Err(MachineCodeVerifierError::new(format!(
            "ISA profile {} is not {PROFILE_ID}",
            check.provenance.isa_profile_id
        )));
    }
    Ok(())
}
