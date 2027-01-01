//! NEC V30 native-mode typed instruction model and static byte analysis.
//!
//! `BRKEM` is classified as a transfer out of the native static-analysis
//! boundary. This crate does not execute V30 instructions or decode the
//! subsequent 8080-emulation instruction stream.

#![deny(missing_docs)]

use typed_isa_core::{InlineEncode, UnplacedEncode};

mod analysis;
mod assembler;
mod decode;
#[cfg(test)]
mod decode_tests;
mod display;
#[cfg(test)]
mod display_tests;
mod emit;
#[cfg(test)]
mod emit_tests;
mod expected_write;
mod form;
mod instruction;
#[cfg(test)]
mod instruction_tests;
mod selector;
mod semantics;

pub use analysis::{PlacedInstruction, ProgramVerificationError, verify_placed_program};
pub use assembler::{AssembledProgram, Assembler, AssemblerError, InstructionSpan, ResolvedLayout};
pub use expected_write::ExpectedWriteVerifier;
pub use form::{CanonicalInstruction, InstructionForm, Mnemonic, OperandForm, SemanticPrefix};
pub use selector::{
    ModRmEncodingClass, PrimaryOpcodeClass, SecondaryOpcodeClass, SecondaryOperandEncoding,
    classify_primary_modrm, classify_primary_opcode, classify_secondary_modrm,
    classify_secondary_opcode,
};
pub use semantics::{
    AnalysisPoint, Boundary, ControlFlow, ExternalProcessorFamily, Flag, IndirectTarget,
    InstructionSemantics, InterruptState, Location, MemoryLocation, OffsetAddress, PortLocation,
    Reference, SegmentSelection, SemanticError, base_registers, divide_error_entry,
};

pub use instruction::{
    BitFieldLength, BitFieldLengthError, BitIndex, CallTarget, Cond as Condition,
    EffectiveAddressDisplacement, EffectiveAddressError, EscapeOpcode, EscapeOpcodeError,
    ExternalRegister, ExternalRegisterError, FloatingPointOperand, Fpo2Opcode, Fpo2OpcodeError,
    InstructionKind as Instruction, JmpTarget, LoopCondition, Mem as EffectiveAddress,
    MemBase as EffectiveAddressBase, OpSize as OperandSize, Operand, PortAddr as PortAddress,
    Reg8 as Register8, Reg16 as Register16, RegisterIndexError, SegOff as CodeLocation, ShiftCount,
    SignedImmediate, Sreg as SegmentRegister,
};

/// Stable identifier for the exact CPU profile implemented by this crate.
pub const PROFILE_ID: &str = "v30";

/// Shared-protocol marker for the NEC V30 native-mode profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct V30;

/// A native V30 prefix byte preserved in source order by static decoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefix {
    /// The segment form.
    Segment(SegmentRegister),
    /// The bus lock form.
    BusLock,
    /// The repne form.
    Repne,
    /// The rep form.
    Rep,
    /// The repnc form.
    Repnc,
    /// The repc form.
    Repc,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
/// A source-ordered sequence of native V30 prefix bytes.
pub struct PrefixSequence(Vec<Prefix>);

impl PrefixSequence {
    /// Borrows the preserved prefixes in source order.
    pub fn as_slice(&self) -> &[Prefix] {
        &self.0
    }

    /// Returns whether no prefixes were preserved.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// One strictly decoded native-mode instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedInstruction {
    /// The typed instruction.
    pub instruction: Instruction,
    /// The encoded instruction length in bytes.
    pub byte_len: usize,
    /// The preserved semantic prefix sequence.
    pub prefixes: PrefixSequence,
    source_bytes: Vec<u8>,
}

impl DecodedInstruction {
    /// Exact validated source serialization consumed by this decode result.
    pub fn source_bytes(&self) -> &[u8] {
        &self.source_bytes
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
/// Failure returned while strictly decoding one native-mode instruction.
pub enum DecodeError {
    #[error("input bytes truncated: needed at least {needed}, got {got}")]
    /// The truncated form.
    Truncated {
        /// The minimum required input length.
        needed: usize,
        /// The available input length.
        got: usize,
    },
    #[error("reserved or unsupported native V30 selector at byte {opcode:#04X}")]
    /// The reserved selector form.
    ReservedSelector {
        /// The rejected opcode.
        opcode: u8,
    },
    #[error("invalid native V30 encoding")]
    /// The invalid encoding form.
    InvalidEncoding,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
/// Failure returned when a typed instruction has no executable native V30 encoding.
pub enum EncodeError {
    #[error("instruction has no valid native V30 encoding")]
    /// The invalid instruction form.
    InvalidInstruction,
    #[error("raw or reserved bytes cannot be emitted as an instruction")]
    /// The raw bytes not executable form.
    RawBytesNotExecutable,
}

/// Decode the first native-mode V30 instruction in `bytes`.
pub fn decode_bytes(bytes: &[u8]) -> Result<DecodedInstruction, DecodeError> {
    let (instruction, source) = decode_prefix(bytes)?;
    Ok(DecodedInstruction {
        instruction,
        byte_len: source.len(),
        prefixes: PrefixSequence(parse_prefixes(source).collect()),
        source_bytes: source.to_vec(),
    })
}

fn decode_prefix(bytes: &[u8]) -> Result<(Instruction, &[u8]), DecodeError> {
    if bytes.is_empty() {
        return Err(DecodeError::Truncated { needed: 1, got: 0 });
    }
    let decoded =
        decode::decode(bytes, CodeLocation { seg: 0, off: 0 }).map_err(|error| match error {
            decode::DecodeError::Truncated { needed, got } => {
                DecodeError::Truncated { needed, got }
            }
        })?;
    if let Some(raw) = unknown_raw(&decoded.kind) {
        if let Some(needed) = inferred_truncated_len(bytes) {
            return Err(DecodeError::Truncated {
                needed,
                got: bytes.len(),
            });
        }
        let opcode = raw.first().copied().unwrap_or(bytes[0]);
        return Err(DecodeError::ReservedSelector { opcode });
    }
    let canonical_bytes =
        canonical_encoding(&decoded.kind).map_err(|_| DecodeError::InvalidEncoding)?;
    // Only the last prefix of each class governs the instruction.
    // Retain the full run in the source slice, even when not requested
    // as an owned PrefixSequence.
    let mut repeat = None;
    let mut segment = None;
    for prefix in parse_prefixes(decoded.bytes) {
        match prefix {
            Prefix::Segment(_) => segment = Some(prefix),
            Prefix::BusLock => {}
            Prefix::Rep | Prefix::Repne | Prefix::Repc | Prefix::Repnc => repeat = Some(prefix),
        }
    }
    let canonical_segment =
        parse_prefixes(&canonical_bytes).find(|prefix| matches!(prefix, Prefix::Segment(_)));
    if repeat.is_some_and(|p| !instruction_has_prefix(&decoded.kind, p))
        || segment != canonical_segment
    {
        return Err(DecodeError::InvalidEncoding);
    }
    Ok((decoded.kind, decoded.bytes))
}

fn instruction_has_prefix(instruction: &Instruction, prefix: Prefix) -> bool {
    match (instruction, prefix) {
        (Instruction::Rep(_), Prefix::Rep)
        | (Instruction::Repne(_), Prefix::Repne)
        | (Instruction::Repc(_), Prefix::Repc)
        | (Instruction::Repnc(_), Prefix::Repnc) => true,
        (Instruction::BusLock(inner), prefix) => instruction_has_prefix(inner, prefix),
        (
            Instruction::SegmentOverride {
                instruction: inner, ..
            },
            prefix,
        ) => instruction_has_prefix(inner, prefix),
        _ => false,
    }
}

fn unknown_raw(mut instruction: &Instruction) -> Option<&[u8]> {
    // A rejected prefix chain may be arbitrarily deep. Check for raw
    // payloads first, without recursing through unvalidated wrappers.
    loop {
        instruction = match instruction {
            Instruction::Unknown { raw } => return Some(raw),
            Instruction::Rep(inner)
            | Instruction::Repne(inner)
            | Instruction::Repc(inner)
            | Instruction::Repnc(inner)
            | Instruction::BusLock(inner)
            | Instruction::SegmentOverride {
                instruction: inner, ..
            } => inner,
            _ => return None,
        };
    }
}

fn inferred_truncated_len(bytes: &[u8]) -> Option<usize> {
    let prefix_count = bytes
        .iter()
        .take(15)
        .take_while(|byte| {
            matches!(
                byte,
                0x26 | 0x2e | 0x36 | 0x3e | 0xf0 | 0xf2 | 0xf3 | 0x64 | 0x65
            )
        })
        .count();
    if prefix_count == bytes.len() && prefix_count < 15 {
        return Some(prefix_count + 1);
    }
    let opcode_offset = bytes.iter().take(15).position(|byte| {
        !matches!(
            byte,
            0x26 | 0x2e | 0x36 | 0x3e | 0xf0 | 0xf2 | 0xf3 | 0x64 | 0x65
        )
    });
    if let Some(opcode_offset) = opcode_offset {
        if bytes.len() == opcode_offset + 1 && bytes[opcode_offset] == 0x0f {
            return Some(opcode_offset + 2);
        }
        if bytes.len() == opcode_offset + 1
            && classify_primary_modrm(bytes[opcode_offset], 0) != ModRmEncodingClass::NotUsed
        {
            return Some(opcode_offset + 2);
        }
        if bytes.len() == opcode_offset + 2
            && bytes[opcode_offset] == 0x0f
            && let SecondaryOpcodeClass::Instruction { operands, .. } =
                classify_secondary_opcode(bytes[opcode_offset + 1])
            && !matches!(operands, SecondaryOperandEncoding::None)
        {
            return Some(opcode_offset + 3);
        }
    }
    if bytes.len() >= 15 {
        return None;
    }
    let mut probe = bytes.to_vec();
    probe.resize(15, 0);
    let decoded = decode::decode(&probe, CodeLocation { seg: 0, off: 0 }).ok()?;
    if unknown_raw(&decoded.kind).is_some() || decoded.bytes.len() <= bytes.len() {
        return None;
    }
    canonical_encoding(&decoded.kind).ok()?;
    Some(decoded.bytes.len())
}

/// Lower a typed native-mode instruction to canonical bytes.
pub fn encode_bytes(instruction: &Instruction) -> Result<Vec<u8>, EncodeError> {
    V30::with_unplaced(instruction, <[u8]>::to_vec)
}

fn canonical_encoding(instruction: &Instruction) -> Result<emit::Bytes, EncodeError> {
    if unknown_raw(instruction).is_some() {
        return Err(EncodeError::RawBytesNotExecutable);
    }
    if !has_canonical_prefix_structure(instruction, 0) {
        return Err(EncodeError::InvalidInstruction);
    }
    emit::canonical(instruction).map_err(|_| EncodeError::InvalidInstruction)
}

fn has_canonical_prefix_structure(instruction: &Instruction, minimum_rank: u8) -> bool {
    let (rank, inner) = match instruction {
        Instruction::BusLock(inner) => (0, inner.as_ref()),
        Instruction::SegmentOverride {
            instruction: inner, ..
        } => (1, inner.as_ref()),
        Instruction::Rep(inner)
        | Instruction::Repne(inner)
        | Instruction::Repc(inner)
        | Instruction::Repnc(inner) => (2, inner.as_ref()),
        _ => return true,
    };
    rank >= minimum_rank && has_canonical_prefix_structure(inner, rank + 1)
}

/// Formats one typed instruction using the crate's stable assembly notation.
pub fn format_instruction(instruction: &Instruction) -> String {
    display::format_kind(instruction)
}

impl typed_isa_core::TypedIsa for V30 {
    const PROFILE_ID: &'static str = PROFILE_ID;

    type Instruction = Instruction;
    type Form = InstructionForm;
    type CodeLocation = CodeLocation;
    type DecodeError = DecodeError;
    type EncodeError = EncodeError;

    fn form(instruction: &Self::Instruction) -> Result<Self::Form, Self::EncodeError> {
        InstructionForm::of(instruction).ok_or(EncodeError::RawBytesNotExecutable)
    }

    fn decode_one(
        source: &[u8],
        at: &Self::CodeLocation,
    ) -> Result<typed_isa_core::DecodedInstruction<Self::Instruction>, Self::DecodeError> {
        Ok(
            Self::with_decoded(source, at, typed_isa_core::DecodedInstruction::from_slice)?
                .expect("a decoded instruction consumes at least one byte"),
        )
    }

    fn with_decoded<R>(
        source: &[u8],
        _at: &Self::CodeLocation,
        consume: impl FnOnce(Self::Instruction, &[u8]) -> R,
    ) -> Result<R, Self::DecodeError> {
        let (instruction, bytes) = decode_prefix(source)?;
        Ok(consume(instruction, bytes))
    }

    fn encode_one(
        instruction: &Self::Instruction,
        _at: &Self::CodeLocation,
    ) -> Result<typed_isa_core::InstructionBytes, Self::EncodeError> {
        Ok(
            typed_isa_core::InstructionBytes::new(encode_bytes(instruction)?)
                .expect("encoded V30 instructions are non-empty"),
        )
    }
}

impl InlineEncode for V30 {
    fn with_encoded<R>(
        instruction: &Instruction,
        _at: &CodeLocation,
        consume: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, EncodeError> {
        Self::with_unplaced(instruction, consume)
    }
}

impl UnplacedEncode for V30 {
    fn with_unplaced<R>(
        instruction: &Instruction,
        consume: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, EncodeError> {
        Ok(consume(&canonical_encoding(instruction)?))
    }
}

impl typed_isa_core::StaticSemantics for V30 {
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
        semantics::semantics(instruction, *at)
    }

    fn decode_with_semantics(
        source: &[u8],
        at: &AnalysisPoint,
    ) -> typed_isa_core::DecodedSemanticsResult<Self> {
        let decoded = <Self as typed_isa_core::TypedIsa>::decode_one(source, &at.location)
            .map_err(typed_isa_core::SourceSemanticsError::Decode)?;
        let facts = semantics::for_extent(decoded.instruction(), *at, decoded.source().len().get())
            .map_err(typed_isa_core::SourceSemanticsError::Semantics)?;
        Ok((decoded, facts))
    }

    fn storage_relation(
        left: &Self::Location,
        right: &Self::Location,
    ) -> typed_isa_core::StorageRelation {
        semantics::storage_relation(left, right)
    }
}

fn parse_prefixes(bytes: &[u8]) -> impl Iterator<Item = Prefix> + '_ {
    bytes.iter().copied().map_while(|byte| match byte {
        0x26 => Some(Prefix::Segment(SegmentRegister::ES)),
        0x2e => Some(Prefix::Segment(SegmentRegister::CS)),
        0x36 => Some(Prefix::Segment(SegmentRegister::SS)),
        0x3e => Some(Prefix::Segment(SegmentRegister::DS)),
        0xf0 => Some(Prefix::BusLock),
        0xf2 => Some(Prefix::Repne),
        0xf3 => Some(Prefix::Rep),
        0x64 => Some(Prefix::Repnc),
        0x65 => Some(Prefix::Repc),
        _ => None,
    })
}

impl typed_isa_core::LocatedPoint for AnalysisPoint {
    type CodeLocation = CodeLocation;

    fn code_location(&self) -> CodeLocation {
        self.location
    }
}
