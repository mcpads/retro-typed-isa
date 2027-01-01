use std::borrow::Cow;

use typed_isa_core::{InstructionSpan, TypedIsa};

use crate::{DecodedInstruction, MachineCodeVerifierError as Failure, ResolvedMachineCode};

type Span<P> = InstructionSpan<<P as TypedIsa>::CodeLocation, <P as TypedIsa>::Instruction>;

/// One contiguous run of executable instructions under a single exact profile.
///
/// Obtain the source independently of the replacement. When using this in a
/// custom verifier, bind the source ID, write and profile before returning it
/// from [`pin_source`](crate::MachineCodeVerifier::pin_source). The consumer
/// owns address mapping, decode mode transitions and control-flow checks.
#[derive(Clone, Debug)]
pub struct TypedSource<'a, P: TypedIsa> {
    bytes: Cow<'a, [u8]>,
    spans: Cow<'a, [Span<P>]>,
    format: fn(&P::Instruction) -> String,
}

impl<'a, P: TypedIsa> TypedSource<'a, P> {
    /// Borrow assembly output. Decode and reassembly check the full span list.
    /// Split off any literals or padding before declaring an executable run.
    pub fn from_spans(bytes: &'a [u8], spans: &'a [Span<P>]) -> Self {
        Self {
            bytes: Cow::Borrowed(bytes),
            spans: Cow::Borrowed(spans),
            format: |i| format!("{i:?}"),
        }
    }

    /// Select a nonempty contiguous run from a larger assembly. Pass the
    /// complete assembly bytes and just the spans for this profile. Rebase
    /// their byte offsets while keeping the original architectural locations.
    pub fn from_run(program: &'a [u8], spans: &[Span<P>]) -> Result<Self, Failure> {
        let invalid = || Failure::new("invalid instruction run in assembly");
        let start = spans.first().ok_or_else(invalid)?.offset;
        let last = spans.last().ok_or_else(invalid)?;
        let end = last
            .offset
            .checked_add(last.bytes.len().get())
            .ok_or_else(invalid)?;
        let bytes = program.get(start..end).ok_or_else(invalid)?;
        let mut spans = spans.to_vec();
        for span in &mut spans {
            span.offset = span.offset.checked_sub(start).ok_or_else(invalid)?;
        }
        let source = Self {
            spans: Cow::Owned(spans),
            ..Self::from_spans(bytes, &[])
        };
        source.visit(|_| Ok(()))?;
        Ok(source)
    }

    /// Use the profile's existing canonical audit notation. The default is
    /// the instruction's Debug representation. Typed equality is always
    /// checked independently of the notation.
    pub fn with_formatter(mut self, format: fn(&P::Instruction) -> String) -> Self {
        self.format = format;
        self
    }

    /// Keep the assembled source when its original owner leaves scope.
    pub fn into_owned(self) -> TypedSource<'static, P> {
        TypedSource {
            bytes: Cow::Owned(self.bytes.into_owned()),
            spans: Cow::Owned(self.spans.into_owned()),
            format: self.format,
        }
    }

    /// The exact bytes emitted by the source.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Map every byte from its instruction's architectural location and
    /// zero-based byte index within that instruction. Refuse holes, mirrors
    /// that lead elsewhere, and discontinuities within an instruction.
    pub fn check_placement(
        &self,
        offset: usize,
        image_offset: impl Fn(&P::CodeLocation, usize) -> Option<usize>,
    ) -> Result<(), Failure> {
        offset
            .checked_add(self.bytes.len())
            .ok_or_else(|| Failure::new("image range overflow"))?;
        self.visit(|span| {
            for byte in 0..span.bytes.len().get() {
                let expected = offset + span.offset + byte;
                if image_offset(&span.location, byte) != Some(expected) {
                    return Err(Failure::new(format!(
                        "instruction at {:?} byte {byte} does not map to image offset {expected:#x}",
                        span.location
                    )));
                }
            }
            Ok(())
        })
    }

    fn visit(&self, mut check: impl FnMut(&Span<P>) -> Result<(), Failure>) -> Result<(), Failure> {
        let mut offset = 0;
        for span in self.spans.iter() {
            if span.offset != offset || !self.bytes[offset..].starts_with(span.bytes.as_slice()) {
                return Err(Failure::new(format!(
                    "instruction span mismatch at {offset:#x}"
                )));
            }
            check(span)?;
            offset += span.bytes.len().get();
        }
        if offset == 0 || offset != self.bytes.len() {
            return Err(Failure::new(
                "instruction spans must cover a nonempty code run",
            ));
        }
        Ok(())
    }

    fn decode_each(
        &self,
        bytes: &[u8],
        mut check: impl FnMut(&[u8], DecodedInstruction) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        if bytes != self.bytes() {
            return Err(Failure::new("replacement differs from typed source"));
        }
        self.visit(|span| {
            let instruction =
                P::with_decoded(&bytes[span.offset..], &span.location, |op, source| {
                    (op == span.instruction && source == span.bytes.as_slice()).then_some(op)
                })
                .map_err(|e| Failure::new(e.to_string()))?
                .ok_or_else(|| {
                    Failure::new(format!("decoded instruction differs at {:#x}", span.offset))
                })?;
            let encoded = P::encode_one(&instruction, &span.location)
                .map_err(|e| Failure::new(e.to_string()))?;
            if encoded != span.bytes {
                return Err(Failure::new(format!(
                    "re-encoding differs at {:#x}",
                    span.offset
                )));
            }
            check(
                encoded.as_slice(),
                DecodedInstruction {
                    offset: span.offset,
                    len: span.bytes.len().get(),
                    canonical: (self.format)(&instruction),
                },
            )
        })
    }
}

impl<P: TypedIsa> TypedSource<'static, P> {
    /// Encode an independently specified fragment. `location` receives the
    /// byte offset in the instruction stream, never a destination file offset.
    /// This checks encoding identity. The caller must separately validate
    /// control flow, including any delay slot outside this fragment.
    pub fn encode(
        instructions: impl IntoIterator<Item = P::Instruction>,
        location: impl Fn(usize) -> Option<P::CodeLocation>,
    ) -> Result<Self, Failure> {
        let mut bytes = Vec::new();
        let mut spans = Vec::new();
        for instruction in instructions {
            let offset = bytes.len();
            let location = location(offset)
                .ok_or_else(|| Failure::new(format!("missing code location at {offset:#x}")))?;
            let encoded =
                P::encode_one(&instruction, &location).map_err(|e| Failure::new(e.to_string()))?;
            bytes.extend_from_slice(encoded.as_slice());
            spans.push(InstructionSpan {
                offset,
                location,
                bytes: encoded,
                instruction,
            });
        }
        let source = Self {
            bytes: Cow::Owned(bytes),
            spans: Cow::Owned(spans),
            format: |i| format!("{i:?}"),
        };
        source.decode_each(source.bytes(), |_, _| Ok(()))?;
        Ok(source)
    }
}

impl<P: TypedIsa> ResolvedMachineCode for TypedSource<'_, P> {
    fn assembled_bytes(&self) -> &[u8] {
        self.bytes()
    }

    fn decode(&self, bytes: &[u8]) -> Result<Vec<DecodedInstruction>, Failure> {
        let mut records = Vec::with_capacity(self.spans.len());
        self.decode_each(bytes, |_, record| {
            records.push(record);
            Ok(())
        })?;
        Ok(records)
    }

    fn reassemble(&self, bytes: &[u8], records: &[DecodedInstruction]) -> Result<Vec<u8>, Failure> {
        let mut result = Vec::with_capacity(bytes.len());
        let mut records = records.iter();
        let changed = || Failure::new("changed typed decode records");
        self.decode_each(bytes, |encoded, record| {
            if records.next() != Some(&record) {
                return Err(changed());
            }
            result.extend_from_slice(encoded);
            Ok(())
        })?;
        if records.next().is_some() {
            return Err(changed());
        }
        Ok(result)
    }
}

pub(super) trait StoredSource: Send + Sync {
    fn pin(&self) -> Box<dyn ResolvedMachineCode + '_>;
}

impl<P: TypedIsa> StoredSource for TypedSource<'_, P>
where
    P::CodeLocation: Send + Sync,
    P::Instruction: Send + Sync,
{
    fn pin(&self) -> Box<dyn ResolvedMachineCode + '_> {
        Box::new(
            TypedSource::<P>::from_spans(self.bytes(), &self.spans).with_formatter(self.format),
        )
    }
}
