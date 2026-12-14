use std::marker::PhantomData;

use crate::{AssembledProgram, I386Profile, format_instruction};
use expected_write::{
    DecodedInstruction as WritePlanInstruction, MachineCodeCheck, MachineCodeVerifier,
    MachineCodeVerifierError, ResolvedMachineCode, TypedSource,
};

/// Expected Write machine-code verifier for one explicit 80386 code mode.
///
/// The resolver maps an external assembly-source identity to an independently
/// assembled program. Variable-length replacement bytes are decoded and
/// re-encoded through the selected profile before admission.
pub struct ExpectedWriteVerifier<Profile, ResolveSource> {
    resolve_source: ResolveSource,
    profile: PhantomData<Profile>,
}

impl<Profile, ResolveSource> ExpectedWriteVerifier<Profile, ResolveSource> {
    /// Creates a verifier with the external assembly-source resolver.
    pub fn new(resolve_source: ResolveSource) -> Self {
        Self {
            resolve_source,
            profile: PhantomData,
        }
    }
}

impl<Profile, ResolveSource> MachineCodeVerifier for ExpectedWriteVerifier<Profile, ResolveSource>
where
    Profile: I386Profile + Send + Sync,
    ResolveSource: Fn(&str) -> Result<AssembledProgram, MachineCodeVerifierError> + Send + Sync,
{
    fn pin_source(
        &self,
        check: &MachineCodeCheck<'_>,
    ) -> Result<Option<Box<dyn ResolvedMachineCode + '_>>, MachineCodeVerifierError> {
        require_profile::<Profile>(check)?;
        let program = (self.resolve_source)(&check.provenance.assembly_source_id)?;
        if program.code_mode() != Profile::CODE_MODE {
            return Err(MachineCodeVerifierError::new(
                "assembled Intel 80386 source uses the wrong code mode",
            ));
        }
        Ok(Some(Box::new(ResolvedProgram::<Profile>(
            program,
            PhantomData,
        ))))
    }
}

struct ResolvedProgram<Profile>(AssembledProgram, PhantomData<Profile>);

impl<Profile: I386Profile> ResolvedMachineCode for ResolvedProgram<Profile> {
    fn assembled_bytes(&self) -> &[u8] {
        self.0.bytes()
    }

    fn decode(
        &self,
        replacement: &[u8],
    ) -> Result<Vec<WritePlanInstruction>, MachineCodeVerifierError> {
        typed_source::<Profile>(&self.0)?.decode(replacement)
    }

    fn reassemble(
        &self,
        replacement: &[u8],
        instructions: &[WritePlanInstruction],
    ) -> Result<Vec<u8>, MachineCodeVerifierError> {
        typed_source::<Profile>(&self.0)?.reassemble(replacement, instructions)
    }
}

fn typed_source<Profile: I386Profile>(
    program: &AssembledProgram,
) -> Result<TypedSource<'_, Profile>, MachineCodeVerifierError> {
    let source = TypedSource::<Profile>::from_spans(program.bytes(), program.instruction_spans())
        .with_formatter(format_instruction);
    let origin = program.origin();
    source.check_placement(0, |pc, byte| {
        if pc.selector() != origin.selector() {
            return None;
        }
        let address = pc.checked_add_offset(Profile::CODE_MODE, byte)?;
        usize::try_from(address.offset().checked_sub(origin.offset())?).ok()
    })?;
    Ok(source)
}

fn require_profile<Profile: I386Profile>(
    check: &MachineCodeCheck<'_>,
) -> Result<(), MachineCodeVerifierError> {
    if check.provenance.isa_profile_id != Profile::PROFILE_ID {
        return Err(MachineCodeVerifierError::new(format!(
            "ISA profile {} is not {}",
            check.provenance.isa_profile_id,
            Profile::PROFILE_ID,
        )));
    }
    Ok(())
}
