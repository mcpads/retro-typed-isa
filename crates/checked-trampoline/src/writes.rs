//! Pin both checked programs for one immutable-image write plan.
use super::*;
use expected_write::{
    DecodedInstruction, ExpectedWrite, MachineCodeCheck, MachineCodeProvenance,
    MachineCodeVerifier, MachineCodeVerifierError as Failure, ResolvedMachineCode, WriteIntent,
    WritePlan, WritePlanError,
};

/// A checked site and body pinned to two caller-mapped image ranges.
/// Supply a global [WritePlan] with independently authorized machine-code
/// regions. This adapter resolves just these two machine-code sources.
pub struct HookWrites<'a, S: CallProfile> {
    plan: Plan<'a, S>,
    writes: [ExpectedWrite; 2],
    predecessor: Option<(std::ops::Range<usize>, Vec<u8>)>,
}

impl<'a, S: CallProfile> Hook<'a, S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Run [Hook::check_with] and resolve the image offset of every code
    /// byte. Both writes must be contiguous. The owner also namespaces
    /// their source and write IDs. File mapping is independent of runtime
    /// identity, including when data or stack has no image offset. If a
    /// predecessor was supplied, it must map into the same image too.
    pub fn prepare_writes<K: Eq + Hash>(
        &self,
        options: &Options<'_, S>,
        key: impl Fn(&S::CodeLocation) -> K,
        reference_bytes: impl Fn(&S::Reference) -> Option<Vec<S::CodeLocation>>,
        image_offset: impl Fn(&S::CodeLocation) -> Option<usize>,
        owner: &str,
    ) -> Result<HookWrites<'a, S>, Error> {
        if owner.trim().is_empty() {
            return Err(Error::Image);
        }
        let plan = self.check_with(options, key, reference_bytes)?;
        let mapped = |origin: &S::AnalysisPoint, len: usize| {
            let offset = image_offset(&origin.code_location()).ok_or(Error::Image)?;
            let end = offset.checked_add(len).ok_or(Error::Image)?;
            for i in 0..len {
                let loc = S::advance(origin, i).ok_or(Error::Image)?.code_location();
                if image_offset(&loc) != Some(offset + i) {
                    return Err(Error::Image);
                }
            }
            Ok(offset..end)
        };
        let predecessor = if let Some(bytes) = options.preceding {
            let (start, _) = S::check_preceding(&self.entry, bytes)?;
            Some((mapped(&start, bytes.len())?, bytes.to_vec()))
        } else {
            None
        };
        let window =
            |role: &str, origin: &S::AnalysisPoint, expected: &[u8], program: &S::Program| {
                let bytes = S::program_bytes(program);
                if bytes.len() != expected.len() {
                    return Err(Error::Image);
                }
                let range = mapped(origin, bytes.len())?;
                if predecessor
                    .as_ref()
                    .is_some_and(|(p, _)| p.start < range.end && range.start < p.end)
                {
                    return Err(Error::Overlap);
                }
                let offset = range.start;
                let id = format!("{owner}.{role}");
                Ok(ExpectedWrite {
                    owner: owner.into(),
                    purpose: format!("install checked hook {role}"),
                    offset,
                    expected_original: expected.to_vec(),
                    replacement: bytes.to_vec(),
                    intent: WriteIntent::MachineCode(MachineCodeProvenance {
                        assembly_source_id: id.clone(),
                        isa_profile_id: S::PROFILE_ID.into(),
                    }),
                    id,
                })
            };
        let writes = [
            window("site", &self.entry, plan.original, &plan.site)?,
            window("body", &self.trampoline, plan.displaced_free, &plan.body)?,
        ];
        let [a, b] = &writes;
        if a.offset < b.offset + b.replacement.len() && b.offset < a.offset + a.replacement.len() {
            return Err(Error::Overlap);
        }
        Ok(HookWrites {
            plan,
            writes,
            predecessor,
        })
    }
}

impl<'a, S: CallProfile> HookWrites<'a, S> {
    /// Inspect the exact static plan used to prepare both writes.
    pub fn plan(&self) -> &Plan<'a, S> {
        &self.plan
    }

    /// Append both writes. Use this object as the source verifier for these
    /// IDs when composing multiple verifiers in one project. In this case
    /// the consumer must also call [Self::check_predecessor] on the output.
    pub fn add_to(&self, mut plan: WritePlan) -> WritePlan {
        plan.writes.extend_from_slice(&self.writes);
        plan
    }

    /// Check that an explicitly supplied predecessor still matches the
    /// image. This is automatic for [Self::apply] and [Self::audit].
    pub fn check_predecessor(&self, image: &[u8]) -> Result<(), WritePlanError> {
        if let Some((range, expected)) = &self.predecessor
            && image.get(range.clone()) != Some(expected.as_slice())
        {
            return Err(WritePlanError::MachineCodeVerification {
                write_id: self.writes[0].id.clone(),
                stage: "predecessor",
                message: format!(
                    "preceding instruction changed at file offset {:#x}",
                    range.start
                ),
            });
        }
        Ok(())
    }

    /// Add both writes to an independently declared layout and verify all
    /// input, region and machine-code checks before returning a new image.
    pub fn apply(&self, baseline: &[u8], layout: WritePlan) -> Result<Vec<u8>, WritePlanError> {
        let output = self.add_to(layout).apply(baseline, Some(self))?;
        self.check_predecessor(&output)?;
        Ok(output)
    }

    /// Audit an externally produced image against the same two writes and
    /// layout. As for [Self::apply], do not pre-add the hook writes.
    pub fn audit(
        &self,
        baseline: &[u8],
        output: &[u8],
        layout: WritePlan,
    ) -> Result<(), WritePlanError> {
        self.add_to(layout).audit(baseline, output, Some(self))?;
        self.check_predecessor(output)
    }
}

impl<S: CallProfile> MachineCodeVerifier for HookWrites<'_, S> {
    fn pin_source(
        &self,
        check: &MachineCodeCheck<'_>,
    ) -> Result<Option<Box<dyn ResolvedMachineCode + '_>>, Failure> {
        self.check_predecessor(check.baseline)
            .map_err(|e| Failure::new(e.to_string()))?;
        let (_, program) = self
            .writes
            .iter()
            .zip([&self.plan.site, &self.plan.body])
            .find(|(w, _)| {
                *w == check.write
                    && matches!(&w.intent, WriteIntent::MachineCode(p) if p == check.provenance)
            })
            .ok_or_else(|| Failure::new("write differs from pinned hook source or placement"))?;
        Ok(Some(Box::new(ProgramSource::<S>(program))))
    }
}

/// Borrow a checked program for the decode and reassembly steps of
/// [MachineCodeVerifier::pin_source]. Every byte must belong to an
/// instruction span. Keep padding and literal data in separate writes.
///
/// The caller must first identify the program independently of the output
/// bytes and check its profile, write identity and image placement.
pub struct ProgramSource<'a, S: CallProfile>(pub &'a S::Program);

impl<S: CallProfile> ResolvedMachineCode for ProgramSource<'_, S> {
    fn assembled_bytes(&self) -> &[u8] {
        S::program_bytes(self.0)
    }
    fn decode(&self, bytes: &[u8]) -> Result<Vec<DecodedInstruction>, Failure> {
        let mismatch = || Failure::new("hook decode differs from checked instruction spans");
        if bytes != self.assembled_bytes() {
            return Err(mismatch());
        }
        let mut offset = 0;
        let mut records = Vec::new();
        for span in S::instructions(self.0) {
            let decoded = S::decode_one(&bytes[offset..], &span.location)
                .map_err(|e| Failure::new(e.to_string()))?;
            if span.offset != offset
                || decoded.source() != &span.bytes
                || decoded.instruction() != &span.instruction
            {
                return Err(mismatch());
            }
            let len = decoded.source().len().get();
            records.push(DecodedInstruction {
                offset,
                len,
                canonical: format!("{:?}", decoded.instruction()),
            });
            offset += len;
        }
        if offset != bytes.len() {
            return Err(mismatch());
        }
        Ok(records)
    }
    fn reassemble(&self, bytes: &[u8], records: &[DecodedInstruction]) -> Result<Vec<u8>, Failure> {
        if self.decode(bytes)? != records {
            return Err(Failure::new("changed hook decode records"));
        }
        let mut encoded = Vec::with_capacity(bytes.len());
        for span in S::instructions(self.0) {
            let d = S::decode_one(&bytes[span.offset..], &span.location)
                .map_err(|e| Failure::new(e.to_string()))?;
            let b = S::encode_one(d.instruction(), &span.location)
                .map_err(|e| Failure::new(e.to_string()))?;
            encoded.extend_from_slice(b.as_slice());
        }
        Ok(encoded)
    }
}
