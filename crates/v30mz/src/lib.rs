//! Static NEC V30MZ profile for WonderSwan executable code.
//!
//! The normative sources are NEC's [*V30MZ 16-Bit Microprocessor Core
//! Hardware Preliminary User's Manual*][hardware-manual], document
//! A13761EJ1V0UM00, and the companion [*16-Bit V Series Instruction User's
//! Manual*][instruction-manual]. The hardware manual defines the exact V30MZ
//! boundary: unlike V30HL, V30MZ does not implement the `0F` extension space or
//! the `REPC` and `REPNC` prefixes. Those encodings fail closed here.
//!
//! The V30 crate supplies shared, typed V-series operands and the common
//! 8086/80186 encoding machinery. It is an implementation component, not the
//! coverage oracle. The V30MZ selector census is derived independently from
//! the NEC manuals.
//!
//! For shift and rotate flags this WonderSwan profile uses the V Series
//! instruction tables and [WSCpuTest 0.7.6][shift-flags]. Rotates preserve
//! AC, P, S and Z. Even at a masked count of zero, V is replaced and left
//! operations use the incoming CY to compute it.
//!
//! To inspect an original instruction, keep its consumed extent. The
//! zero displacement below takes an extra byte in the source image.
//!
//! ```
//! use typed_isa_core::{ControlAction, StaticSemantics};
//! use v30mz::{AnalysisPoint, CodeLocation, InterruptState, V30Mz};
//!
//! let at = AnalysisPoint::new(CodeLocation { seg: 0x2000, off: 0x100 }, InterruptState::Enabled);
//! let (decoded, facts) = V30Mz::decode_with_semantics(&[0xff, 0x57, 0, 0x90], &at)?;
//! assert_eq!(decoded.source().as_slice(), [0xff, 0x57, 0]);
//! let ControlAction::LinkedTransfer { return_site, .. } = facts.control_flow.action else {
//!     panic!("expected a call")
//! };
//! assert_eq!(return_site.location.off, 0x103);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Execution, timing, peripherals, and simulation are outside this crate.
//!
//! [hardware-manual]: https://www.renesas.com/en/document/lbr/v30mztm-hardware-preliminary
//! [instruction-manual]: https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction
//! [shift-flags]: https://github.com/FluBBaOfWard/WSCpuTest/blob/33e0d3b50b244659c423d64858ea7cf15a089d93/README.md#rol

#![deny(missing_docs)]

use typed_isa_core::{
    DecodedInstruction as ProtocolDecodedInstruction, InlineEncode, InstructionBytes, TypedIsa,
    UnplacedEncode,
};

mod assembler;
mod expected_write;
mod semantics;

pub use assembler::{AssembledProgram, Assembler, AssemblerError, InstructionSpan};
pub use expected_write::ExpectedWriteVerifier;
pub use v30::Instruction as VSeriesInstruction;
pub use v30::{
    AnalysisPoint, Boundary, CallTarget, CodeLocation, Condition, ControlFlow, EffectiveAddress,
    EffectiveAddressBase, EffectiveAddressDisplacement, EffectiveAddressError, EscapeOpcode,
    ExternalProcessorFamily, Flag, FloatingPointOperand, IndirectTarget, InstructionSemantics,
    InterruptState, JmpTarget, Location, LoopCondition, MemoryLocation, OffsetAddress, Operand,
    OperandForm, OperandSize, PortAddress, PortLocation, Reference, Register8, Register16,
    SegmentRegister, SegmentSelection, SemanticError, SemanticPrefix, ShiftCount, SignedImmediate,
};

/// Stable identifier for the exact CPU profile implemented by this crate.
pub const PROFILE_ID: &str = env!("CARGO_PKG_NAME");

/// V30MZ implementation of the workspace-wide static ISA protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct V30Mz;

/// A typed instruction proven to have a valid V30MZ encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instruction(VSeriesInstruction);

impl Instruction {
    /// Validate a common V-series instruction against the V30MZ profile boundary.
    ///
    /// Instructions whose canonical encoding uses a V30HL-only or otherwise
    /// undefined V30MZ primary opcode are rejected.
    pub fn new(instruction: VSeriesInstruction) -> Result<Self, EncodeError> {
        with_mz_encoding(&instruction, |_| ())?;
        Ok(Self(instruction))
    }

    /// Borrow the shared V-series semantic instruction.
    pub fn as_v_series(&self) -> &VSeriesInstruction {
        &self.0
    }

    /// Consume this profile proof and return the shared V-series instruction.
    pub fn into_v_series(self) -> VSeriesInstruction {
        self.0
    }

    /// Return the semantic encoding form of this validated instruction.
    pub fn form(&self) -> InstructionForm {
        InstructionForm(
            v30::InstructionForm::of(&self.0)
                .expect("validated V30MZ instructions have a V-series instruction form"),
        )
    }
}

impl TryFrom<VSeriesInstruction> for Instruction {
    type Error = EncodeError;

    fn try_from(value: VSeriesInstruction) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

/// The common V-series form of a V30MZ-valid instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstructionForm(v30::InstructionForm);

impl InstructionForm {
    /// Borrow the common V-series form selected by this V30MZ instruction.
    pub fn as_v_series(&self) -> &v30::InstructionForm {
        &self.0
    }
}

/// A V30MZ prefix byte preserved in source order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefix {
    /// Override the default segment for the following instruction.
    Segment(SegmentRegister),
    /// Assert exclusive bus access for a supported read-modify-write instruction.
    BusLock,
    /// Repeat a supported string operation while the zero flag is clear.
    Repne,
    /// Repeat a supported string operation, using its profile-defined flag condition.
    Rep,
}

/// Source-ordered prefix bytes consumed before one V30MZ instruction.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PrefixSequence(Vec<Prefix>);

impl PrefixSequence {
    /// Borrow the decoded prefixes in their original byte order.
    pub fn as_slice(&self) -> &[Prefix] {
        &self.0
    }

    /// Return whether the instruction had no explicit prefix bytes.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// One strictly decoded V30MZ instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedInstruction {
    instruction: Instruction,
    byte_len: usize,
    prefixes: PrefixSequence,
    source_bytes: Vec<u8>,
}

impl DecodedInstruction {
    /// Borrow the typed V30MZ instruction identity.
    pub fn instruction(&self) -> &Instruction {
        &self.instruction
    }

    /// Consume the decode result and return its typed instruction identity.
    pub fn into_instruction(self) -> Instruction {
        self.instruction
    }

    /// Return the complete encoded length, including prefixes.
    pub fn byte_len(&self) -> usize {
        self.byte_len
    }

    /// Borrow the source-ordered prefixes decoded before the instruction.
    pub fn prefixes(&self) -> &PrefixSequence {
        &self.prefixes
    }

    /// Borrow the exact source bytes consumed for this instruction.
    pub fn source_bytes(&self) -> &[u8] {
        &self.source_bytes
    }
}

/// A fail-closed reason that source bytes are not one valid V30MZ instruction.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    /// The source ends before a complete instruction can be decoded.
    #[error("input bytes truncated: needed at least {needed}, got {got}")]
    Truncated {
        /// Minimum byte count required to continue decoding.
        needed: usize,
        /// Byte count available to the decoder.
        got: usize,
    },
    /// The first non-prefix byte is not assigned by the V30MZ profile.
    #[error("undefined V30MZ primary opcode {opcode:#04X}")]
    UndefinedPrimaryOpcode {
        /// Rejected primary opcode byte.
        opcode: u8,
    },
    /// The bytes violate an operand or selector constraint of an assigned opcode.
    #[error("invalid V30MZ encoding")]
    InvalidEncoding,
}

/// A fail-closed reason that a typed value cannot be lowered as V30MZ code.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EncodeError {
    /// Canonical lowering selected a primary opcode absent from V30MZ.
    #[error("instruction uses undefined V30MZ primary opcode {opcode:#04X}")]
    UndefinedPrimaryOpcode {
        /// Rejected primary opcode byte.
        opcode: u8,
    },
    /// Shared V-series lowering rejected the instruction or its operands.
    #[error(transparent)]
    BaseProfile(v30::EncodeError),
}

const MAX_PREFIXES: usize = 7;

/// Decode the first V30MZ instruction in `bytes`.
pub fn decode_bytes(bytes: &[u8]) -> Result<DecodedInstruction, DecodeError> {
    V30Mz::with_decoded(
        bytes,
        &CodeLocation { seg: 0, off: 0 },
        |instruction, source| DecodedInstruction {
            instruction,
            byte_len: source.len(),
            prefixes: PrefixSequence(parse_prefixes(source)),
            source_bytes: source.to_vec(),
        },
    )
}

// Check the original prefix run before the base decoder normalizes it.
fn check_primary(bytes: &[u8]) -> Result<(), DecodeError> {
    if bytes.is_empty() {
        return Err(DecodeError::Truncated { needed: 1, got: 0 });
    }
    // A13761EJ1V0UM00 p. 15 counts redundant prefixes as well.
    if bytes
        .get(..=MAX_PREFIXES)
        .is_some_and(|prefixes| prefixes.iter().copied().all(is_supported_prefix))
    {
        return Err(DecodeError::InvalidEncoding);
    }
    if let Some(opcode) = first_primary_opcode(bytes)
        && is_undefined_primary(opcode)
    {
        return Err(DecodeError::UndefinedPrimaryOpcode { opcode });
    }
    Ok(())
}

fn base_decode_error(error: v30::DecodeError) -> DecodeError {
    match error {
        v30::DecodeError::Truncated { needed, got } => DecodeError::Truncated { needed, got },
        v30::DecodeError::ReservedSelector { opcode } => {
            DecodeError::UndefinedPrimaryOpcode { opcode }
        }
        v30::DecodeError::InvalidEncoding => DecodeError::InvalidEncoding,
    }
}

/// Lower a typed V30MZ instruction to canonical bytes.
pub fn encode_bytes(instruction: &Instruction) -> Result<Vec<u8>, EncodeError> {
    V30Mz::with_unplaced(instruction, <[u8]>::to_vec)
}

/// Format one V30MZ instruction using the common canonical V-series syntax.
pub fn format_instruction(instruction: &Instruction) -> String {
    v30::format_instruction(instruction.as_v_series())
}

fn with_mz_encoding<R>(
    instruction: &VSeriesInstruction,
    consume: impl FnOnce(&[u8]) -> R,
) -> Result<R, EncodeError> {
    v30::V30::with_unplaced(instruction, |bytes| {
        validate_v30mz_encoding(bytes)?;
        Ok(consume(bytes))
    })
    .map_err(EncodeError::BaseProfile)?
}

fn validate_v30mz_encoding(bytes: &[u8]) -> Result<(), EncodeError> {
    if let Some(opcode) = first_primary_opcode(bytes)
        && is_undefined_primary(opcode)
    {
        return Err(EncodeError::UndefinedPrimaryOpcode { opcode });
    }
    Ok(())
}

fn first_primary_opcode(bytes: &[u8]) -> Option<u8> {
    bytes
        .iter()
        .copied()
        .take(MAX_PREFIXES + 1)
        .find(|byte| !is_supported_prefix(*byte))
}

const fn is_supported_prefix(byte: u8) -> bool {
    matches!(byte, 0x26 | 0x2e | 0x36 | 0x3e | 0xf0 | 0xf2 | 0xf3)
}

const fn is_undefined_primary(byte: u8) -> bool {
    matches!(byte, 0x0f | 0x63 | 0x64 | 0x65 | 0x66 | 0x67 | 0xd6 | 0xf1)
}

fn parse_prefixes(bytes: &[u8]) -> Vec<Prefix> {
    bytes
        .iter()
        .copied()
        .map_while(|byte| match byte {
            0x26 => Some(Prefix::Segment(SegmentRegister::ES)),
            0x2e => Some(Prefix::Segment(SegmentRegister::CS)),
            0x36 => Some(Prefix::Segment(SegmentRegister::SS)),
            0x3e => Some(Prefix::Segment(SegmentRegister::DS)),
            0xf0 => Some(Prefix::BusLock),
            0xf2 => Some(Prefix::Repne),
            0xf3 => Some(Prefix::Rep),
            _ => None,
        })
        .collect()
}

impl TypedIsa for V30Mz {
    const PROFILE_ID: &'static str = PROFILE_ID;

    type Instruction = Instruction;
    type Form = InstructionForm;
    type CodeLocation = CodeLocation;
    type DecodeError = DecodeError;
    type EncodeError = EncodeError;

    fn form(instruction: &Self::Instruction) -> Result<Self::Form, Self::EncodeError> {
        Ok(instruction.form())
    }

    fn decode_one(
        source: &[u8],
        at: &Self::CodeLocation,
    ) -> Result<ProtocolDecodedInstruction<Self::Instruction>, Self::DecodeError> {
        Ok(
            Self::with_decoded(source, at, ProtocolDecodedInstruction::from_slice)?
                .expect("a decoded instruction consumes at least one byte"),
        )
    }

    fn with_decoded<R>(
        source: &[u8],
        at: &Self::CodeLocation,
        consume: impl FnOnce(Self::Instruction, &[u8]) -> R,
    ) -> Result<R, Self::DecodeError> {
        check_primary(source)?;
        v30::V30::with_decoded(source, at, |base, bytes| {
            let instruction = Instruction::new(base).map_err(|_| DecodeError::InvalidEncoding)?;
            Ok(consume(instruction, bytes))
        })
        .map_err(base_decode_error)?
    }

    fn encode_one(
        instruction: &Self::Instruction,
        _at: &Self::CodeLocation,
    ) -> Result<InstructionBytes, Self::EncodeError> {
        let bytes = encode_bytes(instruction)?;
        Ok(InstructionBytes::new(bytes).expect("encoded V30MZ instructions are non-empty"))
    }
}

impl InlineEncode for V30Mz {
    fn with_encoded<R>(
        instruction: &Instruction,
        _at: &CodeLocation,
        consume: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, EncodeError> {
        Self::with_unplaced(instruction, consume)
    }
}

impl UnplacedEncode for V30Mz {
    fn with_unplaced<R>(
        instruction: &Instruction,
        consume: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, EncodeError> {
        with_mz_encoding(instruction.as_v_series(), consume)
    }
}

impl typed_isa_core::StaticSemantics for V30Mz {
    type AnalysisPoint = AnalysisPoint;
    type IndirectTarget = IndirectTarget;
    type Boundary = Boundary;
    type Location = Location;
    type Reference = Reference;
    type SemanticError = SemanticError;

    fn semantics(
        instruction: &Self::Instruction,
        at: &Self::AnalysisPoint,
    ) -> Result<InstructionSemantics, Self::SemanticError> {
        semantics::analyze(instruction.as_v_series(), at)
    }

    fn decode_with_semantics(
        source: &[u8],
        at: &AnalysisPoint,
    ) -> typed_isa_core::DecodedSemanticsResult<Self> {
        use typed_isa_core::SourceSemanticsError as Error;
        check_primary(source).map_err(Error::Decode)?;
        if first_primary_opcode(source) == Some(0x9b) {
            let decoded = <Self as typed_isa_core::TypedIsa>::decode_one(source, &at.location)
                .map_err(Error::Decode)?;
            let facts =
                semantics::poll(at, decoded.source().len().get() - 1).map_err(Error::Semantics)?;
            return Ok((decoded, facts));
        }
        let (base, facts) =
            v30::V30::decode_with_semantics(source, at).map_err(|error| match error {
                Error::Decode(e) => Error::Decode(base_decode_error(e)),
                Error::Encode(e) => Error::Encode(EncodeError::BaseProfile(e)),
                Error::LengthMismatch { decoded, encoded } => {
                    Error::LengthMismatch { decoded, encoded }
                }
                Error::Semantics(e) => Error::Semantics(e),
            })?;
        let bytes = base.source().clone();
        let instruction = Instruction::new(base.into_instruction())
            .map_err(|_| Error::Decode(DecodeError::InvalidEncoding))?;
        let facts =
            semantics::apply(instruction.as_v_series(), at, facts).map_err(Error::Semantics)?;
        Ok((ProtocolDecodedInstruction::new(instruction, bytes), facts))
    }

    fn storage_relation(
        left: &Self::Location,
        right: &Self::Location,
    ) -> typed_isa_core::StorageRelation {
        <v30::V30 as typed_isa_core::StaticSemantics>::storage_relation(left, right)
    }
}

/// One instruction proven to occupy a specific location in a verified program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedInstruction {
    /// Segmented architectural code location used for control-flow resolution.
    pub location: CodeLocation,
    /// Byte offset relative to the beginning of the verified program.
    pub offset: usize,
    /// Complete encoded length, including prefixes.
    pub byte_len: usize,
    /// Typed instruction decoded and re-encoded at this location.
    pub instruction: Instruction,
    /// Static control-flow classification with any direct target resolved.
    pub control_flow: ControlFlow,
}

/// Decode and canonically re-encode every instruction in a placed byte sequence.
///
/// The sequence must remain inside the 64 KiB code segment selected by
/// `origin`. This verifies generated code structure; it does not execute or
/// simulate the program.
pub fn verify_placed_program(
    bytes: &[u8],
    origin: CodeLocation,
) -> Result<Vec<PlacedInstruction>, ProgramVerificationError> {
    if usize::from(origin.off) + bytes.len() > 0x1_0000 {
        return Err(ProgramVerificationError::CodeSegmentBoundary {
            origin,
            byte_len: bytes.len(),
        });
    }

    let mut instructions = Vec::new();
    let mut offset = 0usize;
    while offset < bytes.len() {
        let location = CodeLocation {
            seg: origin.seg,
            off: origin.off + offset as u16,
        };
        let decoded = decode_bytes(&bytes[offset..])
            .map_err(|source| ProgramVerificationError::Decode { location, source })?;
        let reencoded = encode_bytes(decoded.instruction())
            .map_err(|source| ProgramVerificationError::Encode { location, source })?;
        if reencoded != decoded.source_bytes() {
            return Err(ProgramVerificationError::NonCanonicalEncoding { location });
        }
        let control_flow = <V30Mz as typed_isa_core::StaticSemantics>::semantics(
            decoded.instruction(),
            &AnalysisPoint::new(location, InterruptState::Unknown),
        )
        .map_err(|source| ProgramVerificationError::Semantics { location, source })?
        .control_flow;
        let byte_len = decoded.byte_len();
        instructions.push(PlacedInstruction {
            location,
            offset,
            byte_len,
            instruction: decoded.into_instruction(),
            control_flow,
        });
        offset += byte_len;
    }
    Ok(instructions)
}

/// A fail-closed reason that a placed V30MZ program was not statically verified.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProgramVerificationError {
    /// The instruction cannot supply static execution facts.
    #[error("invalid instruction at {location:?}: {source}")]
    Semantics {
        /// The affected code location.
        location: CodeLocation,
        /// CPU-specific error at the instruction.
        source: SemanticError,
    },
    /// The program extends past the end of its starting 64 KiB code segment.
    #[error("program at {origin:?} with {byte_len} bytes crosses the 64 KiB code segment")]
    CodeSegmentBoundary {
        /// Address assigned to the first byte of the program.
        origin: CodeLocation,
        /// Complete byte length that does not fit in the segment.
        byte_len: usize,
    },
    /// Bytes at a placed code location do not decode as a V30MZ instruction.
    #[error("decode failed at {location:?}: {source}")]
    Decode {
        /// Code location at which decoding failed.
        location: CodeLocation,
        /// Profile decode failure.
        source: DecodeError,
    },
    /// A decoded instruction cannot be canonically lowered at its code location.
    #[error("encode failed at {location:?}: {source}")]
    Encode {
        /// Code location of the instruction that could not be lowered.
        location: CodeLocation,
        /// Profile encode failure.
        source: EncodeError,
    },
    /// Source bytes decode successfully but differ from canonical generated code.
    #[error("instruction at {location:?} is not in canonical generated-code form")]
    NonCanonicalEncoding {
        /// Code location of the non-canonical source encoding.
        location: CodeLocation,
    },
}
