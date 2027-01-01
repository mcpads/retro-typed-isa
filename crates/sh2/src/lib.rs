//! Hitachi SH-2 instruction semantics, byte lowering, and checked assembly.
//!
//! This crate covers the fixed-width 16-bit SH-2 CPU instruction profile. It
//! deliberately excludes SH-DSP and later SuperH extensions, execution state,
//! pipeline timing, and simulation.

#![deny(missing_docs)]

use typed_isa_core::{InlineEncode, UnplacedEncode};

/// Stable identifier for the CPU profile implemented by this crate.
pub const PROFILE_ID: &str = env!("CARGO_PKG_NAME");

/// Halfword-aligned 32-bit SH-2 code address.
pub type CodeLocation = u32;

mod assembler;
mod codec;
mod display;
mod encoder;
mod instruction;
mod semantics;

pub use assembler::{AssembledProgram, Assembler, AssemblerError, InstructionSpan};
pub use codec::{DecodeError, DecodedWord, classify_word, decode_bytes, decode_word};
pub use encoder::{EncodeError, VerifyError, encode_bytes, encode_word, verify_placed_program};
pub use instruction::{Instruction, InstructionForm, Register};
pub use semantics::{
    Addressing, Boundary, ControlFlow, IndirectTarget, InstructionSemantics, Location,
    MemoryLocation, Reference, SemanticError, SrField,
};

/// Shared-protocol marker for the SH-2 profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sh2;

impl typed_isa_core::TypedIsa for Sh2 {
    const PROFILE_ID: &'static str = PROFILE_ID;

    type Instruction = Instruction;
    type Form = InstructionForm;
    type CodeLocation = CodeLocation;
    type DecodeError = DecodeError;
    type EncodeError = EncodeError;

    fn form(instruction: &Self::Instruction) -> Result<Self::Form, Self::EncodeError> {
        encode_word(instruction)?;
        Ok(instruction.form())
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
        at: &Self::CodeLocation,
        consume: impl FnOnce(Self::Instruction, &[u8]) -> R,
    ) -> Result<R, Self::DecodeError> {
        let location = *at;
        if location & 1 != 0 {
            return Err(DecodeError::UnalignedCodeLocation { location });
        }
        let instruction = decode_bytes(source)?;
        let bytes = &source[..2];
        Ok(consume(instruction, bytes))
    }

    fn encode_one(
        instruction: &Self::Instruction,
        at: &Self::CodeLocation,
    ) -> Result<typed_isa_core::InstructionBytes, Self::EncodeError> {
        Self::with_encoded(instruction, at, |bytes| {
            typed_isa_core::InstructionBytes::new(bytes)
                .expect("encoded SH-2 instructions are non-empty")
        })
    }
}

impl InlineEncode for Sh2 {
    fn with_encoded<R>(
        instruction: &Self::Instruction,
        at: &Self::CodeLocation,
        consume: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, Self::EncodeError> {
        let location = *at;
        if location & 1 != 0 {
            return Err(EncodeError::UnalignedCodeLocation { location });
        }
        Self::with_unplaced(instruction, consume)
    }
}

impl UnplacedEncode for Sh2 {
    fn with_unplaced<R>(
        instruction: &Self::Instruction,
        consume: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, Self::EncodeError> {
        Ok(consume(&encode_bytes(instruction)?))
    }
}

impl typed_isa_core::StaticSemantics for Sh2 {
    type AnalysisPoint = CodeLocation;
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

    fn refine_delay_slot(
        transfer: &Instruction,
        slot: &Instruction,
        at: &CodeLocation,
        facts: &mut InstructionSemantics,
    ) -> Result<(), SemanticError> {
        semantics::refine_delay_slot(transfer, slot, *at, facts)
    }

    fn storage_relation(
        left: &Self::Location,
        right: &Self::Location,
    ) -> typed_isa_core::StorageRelation {
        semantics::storage_relation(left, right)
    }
}
