//! Zilog-documented Z80 instruction semantics and checked byte generation.
//!
//! Undocumented silicon behavior, redundant prefixes, execution state, cycle
//! timing, and simulation are deliberately outside this profile.
//!
//! Find a relative branch back to the first instruction in a placed sequence.
//!
//! ```
//! use typed_isa_core::{Destination, StaticSemantics};
//! use z80::{Instruction, Z80};
//!
//! let code = Z80::analyze_sequence([
//!     (0x1000, &Instruction::Nop),
//!     (0x1001, &Instruction::Jr(-3)),
//! ]).unwrap();
//! let branch = code.direct_transfers().next().unwrap();
//! assert_eq!(branch.destination, Destination::Internal(0));
//! ```

#![deny(missing_docs)]

/// Stable identifier for the exact CPU profile implemented by this crate.
pub const PROFILE_ID: &str = env!("CARGO_PKG_NAME");

/// Wrapping 16-bit Z80 program-counter location.
pub type CodeLocation = u16;

mod assembler;
mod codec;
mod display;
mod encoder;
mod instruction;
mod semantics;

pub use assembler::{AssembledProgram, Assembler, AssemblerError, InstructionSpan};
pub use codec::{DecodeError, DecodedInstruction, decode_bytes};
pub use encoder::{EncodeError, VerifyError, encode_bytes, verify_placed_program};
pub use instruction::{
    AluOperation, ByteOperand, Condition, IndexRegister, Instruction, InstructionForm,
    InterruptMode, Register16, RotateShiftOperation, StackRegister,
};
pub use semantics::{
    Boundary, ByteRegister, ControlFlow, Flag, IndirectTarget, InstructionSemantics, Location,
    MemoryAddress, PortAddress, Reference, SemanticError,
};

/// Shared-protocol marker for the documented Z80 profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Z80;

impl typed_isa_core::TypedIsa for Z80 {
    const PROFILE_ID: &'static str = PROFILE_ID;

    type Instruction = Instruction;
    type Form = InstructionForm;
    type CodeLocation = CodeLocation;
    type DecodeError = DecodeError;
    type EncodeError = EncodeError;

    fn form(instruction: &Self::Instruction) -> Result<Self::Form, Self::EncodeError> {
        encoder::with_bytes(instruction, |_| instruction.form())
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
        let decoded = decode_bytes(source)?;
        let bytes = &source[..decoded.length()];
        Ok(consume(decoded.into_instruction(), bytes))
    }

    fn encode_one(
        instruction: &Self::Instruction,
        _at: &Self::CodeLocation,
    ) -> Result<typed_isa_core::InstructionBytes, Self::EncodeError> {
        Ok(
            typed_isa_core::InstructionBytes::new(encode_bytes(instruction)?)
                .expect("encoded Z80 instructions are non-empty"),
        )
    }
}

impl typed_isa_core::InlineEncode for Z80 {
    fn with_encoded<R>(
        instruction: &Self::Instruction,
        _at: &Self::CodeLocation,
        consume: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, Self::EncodeError> {
        encoder::with_bytes(instruction, consume)
    }
}

impl typed_isa_core::UnplacedEncode for Z80 {
    fn with_unplaced<R>(
        instruction: &Self::Instruction,
        consume: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, Self::EncodeError> {
        encoder::with_bytes(instruction, consume)
    }
}

impl typed_isa_core::StaticSemantics for Z80 {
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

    fn storage_relation(
        left: &Self::Location,
        right: &Self::Location,
    ) -> typed_isa_core::StorageRelation {
        semantics::storage_relation(left, right)
    }
}
