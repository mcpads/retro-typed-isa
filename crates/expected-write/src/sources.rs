use std::collections::BTreeMap;

use typed_isa_core::TypedIsa;

use crate::{
    ExpectedWrite, MachineCodeCheck, MachineCodeProvenance, MachineCodeVerifier,
    MachineCodeVerifierError as Failure, RegionKind, ResolvedMachineCode, TypedSource, WriteIntent,
    WritePlanError as Error, require_text, typed_source::StoredSource,
};

/// Ownership and immutable-input precondition for one replacement.
#[derive(Clone, Copy, Debug)]
pub struct WriteSite<'a> {
    /// Unique write identifier. [`FixedImagePlan`](crate::FixedImagePlan)
    /// names the corresponding region `{id}-region`.
    pub id: &'a str,
    /// Producer that owns the replacement.
    pub owner: &'a str,
    /// Reason for the edit.
    pub purpose: &'a str,
    /// Start of the reserved range in the image.
    pub offset: usize,
    /// Required input bytes for the entire overlap with the input image.
    pub expected_original: &'a [u8],
}

impl WriteSite<'_> {
    pub(super) fn check_size(&self, replacement: &[u8]) -> Result<(), Error> {
        if self.expected_original.len() != replacement.len() {
            return Err(Error::OriginalLengthMismatch {
                write_id: self.id.into(),
                expected: replacement.len(),
                actual: self.expected_original.len(),
            });
        }
        Ok(())
    }

    pub(super) fn write(&self, bytes: &[u8], intent: WriteIntent) -> Result<ExpectedWrite, Error> {
        require_text("write id", self.id)?;
        require_text("write owner", self.owner)?;
        require_text("write purpose", self.purpose)?;
        if bytes.is_empty() {
            return Err(Error::EmptyWrite {
                write_id: self.id.into(),
            });
        }
        self.offset
            .checked_add(bytes.len())
            .ok_or_else(|| Error::WriteRangeOverflow {
                write_id: self.id.into(),
            })?;
        Ok(ExpectedWrite {
            id: self.id.into(),
            owner: self.owner.into(),
            purpose: self.purpose.into(),
            offset: self.offset,
            expected_original: self.expected_original.into(),
            replacement: bytes.into(),
            intent,
        })
    }
}

/// Verify an existing plan using a borrowed or owned source catalog.
///
/// Resolve each source ID once per machine-code write in each application
/// or audit. The mapper receives that ID, the instruction location and its
/// byte index. It supplies an independent image offset for every byte.
/// Only the submitted writes are checked. Use [`TypedSources`] to authorize
/// specific write and region identities in advance.
///
/// ```
/// use expected_write::{MachineCodeVerifierError, TypedSource, mapped_verifier};
/// use z80::{Assembler, Instruction, Z80};
///
/// let program = Assembler::new().emit(Instruction::Nop).assemble(0x8000).unwrap();
/// let verifier = mapped_verifier(
///     |id| match id {
///         "entry" => Ok(TypedSource::<Z80>::from_spans(
///             program.bytes(), program.instruction_spans(),
///         )),
///         _ => Err(MachineCodeVerifierError::new("unknown entry")),
///     },
///     |_, pc, byte| {
///         let address = pc.checked_add(u16::try_from(byte).ok()?)?;
///         Some(usize::from(address.checked_sub(0x8000)?))
///     },
/// );
/// // Pass Some(&verifier) to WritePlan::apply or WritePlan::audit.
/// ```
pub fn mapped_verifier<'a, P: TypedIsa + 'a>(
    resolve: impl Fn(&str) -> Result<TypedSource<'a, P>, Failure> + 'a,
    image_offset: impl Fn(&str, &P::CodeLocation, usize) -> Option<usize> + 'a,
) -> impl MachineCodeVerifier + 'a {
    MappedVerifier {
        resolve,
        image_offset,
        catalog: std::marker::PhantomData,
    }
}

struct MappedVerifier<'a, R, M> {
    resolve: R,
    image_offset: M,
    // The pinned object can borrow the resolver's output for this lifetime.
    catalog: std::marker::PhantomData<&'a ()>,
}

impl<'a, P: TypedIsa + 'a, R, M> MachineCodeVerifier for MappedVerifier<'a, R, M>
where
    R: Fn(&str) -> Result<TypedSource<'a, P>, Failure>,
    M: Fn(&str, &P::CodeLocation, usize) -> Option<usize>,
{
    fn pin_source(
        &self,
        check: &MachineCodeCheck<'_>,
    ) -> Result<Option<Box<dyn ResolvedMachineCode + '_>>, Failure> {
        if check.provenance.isa_profile_id != P::PROFILE_ID {
            return Err(Failure::new(format!(
                "ISA profile {} is not {}",
                check.provenance.isa_profile_id,
                P::PROFILE_ID
            )));
        }
        let id = &check.provenance.assembly_source_id;
        let source = (self.resolve)(id)?;
        source.check_placement(check.write.offset, |pc, byte| {
            (self.image_offset)(id, pc, byte)
        })?;
        Ok(Some(Box::new(source)))
    }
}

/// Pinned machine-code writes for an existing [`WritePlan`](crate::WritePlan).
///
/// Use the same registry for application and audit. Only machine-code
/// writes present in that plan are checked. The caller owns its region
/// declarations, required write inventory and any resizing.
#[derive(Default)]
pub struct TypedSources(BTreeMap<String, Binding>);

struct Binding {
    region_id: String,
    write: ExpectedWrite,
    source: Box<dyn StoredSource>,
}

impl TypedSources {
    /// Start with no authorized machine-code sources.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registered IDs in sorted order, for [`crate::WritePlan::check_source_inventory`].
    pub fn source_ids(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    /// Register a prepared group of sources together. A duplicate source ID
    /// rejects the entire group and leaves this registry unchanged. The
    /// caller submits the corresponding writes to its plan after success.
    pub fn try_extend(&mut self, group: Self) -> Result<(), Error> {
        if let Some((id, binding)) = group.0.iter().find(|(id, _)| self.0.contains_key(*id)) {
            return Err(Error::MachineCodeVerification {
                write_id: binding.write.id.clone(),
                stage: "register source",
                message: format!("duplicate assembly source {id}"),
            });
        }
        self.0.extend(group.0);
        Ok(())
    }

    /// Map every instruction byte, pin the source to this write in the
    /// specified region, and return the write for inclusion in the plan.
    /// Several runs with distinct IDs and profiles may share one region.
    /// The plan checks the actual input overlap, ownership and final bytes.
    pub fn bind<P: TypedIsa + 'static>(
        &mut self,
        region_id: &str,
        site: WriteSite<'_>,
        source_id: &str,
        source: TypedSource<'_, P>,
        image_offset: impl Fn(&P::CodeLocation, usize) -> Option<usize>,
    ) -> Result<ExpectedWrite, Error>
    where
        P::Instruction: Send + Sync,
        P::CodeLocation: Send + Sync,
    {
        require_text("region id", region_id)?;
        require_text("assembly source id", source_id)?;
        let reject = |message| Error::MachineCodeVerification {
            write_id: site.id.into(),
            stage: "register source",
            message,
        };
        if self.0.contains_key(source_id) {
            return Err(reject(format!("duplicate assembly source {source_id}")));
        }
        source
            .check_placement(site.offset, image_offset)
            .map_err(|e| reject(e.to_string()))?;
        let provenance = MachineCodeProvenance {
            assembly_source_id: source_id.into(),
            isa_profile_id: P::PROFILE_ID.into(),
        };
        let write = site.write(source.bytes(), WriteIntent::MachineCode(provenance))?;
        self.0.insert(
            source_id.into(),
            Binding {
                region_id: region_id.into(),
                write: write.clone(),
                source: Box::new(source.into_owned()),
            },
        );
        Ok(write)
    }
}

impl MachineCodeVerifier for TypedSources {
    fn pin_source(
        &self,
        check: &MachineCodeCheck<'_>,
    ) -> Result<Option<Box<dyn ResolvedMachineCode + '_>>, Failure> {
        let id = &check.provenance.assembly_source_id;
        let binding = self
            .0
            .get(id)
            .ok_or_else(|| Failure::new(format!("unknown code source {id}")))?;
        let write = &binding.write;
        if check.region.kind != RegionKind::MachineCode
            || check.region.id != binding.region_id
            || check.region.range.start > write.offset
            || check.region.range.end < write.offset + write.replacement.len()
            || write != check.write
            || !matches!(&write.intent, WriteIntent::MachineCode(p) if p == check.provenance)
        {
            return Err(Failure::new(format!(
                "write or region differs from code source {id}"
            )));
        }
        Ok(Some(binding.source.pin()))
    }
}
