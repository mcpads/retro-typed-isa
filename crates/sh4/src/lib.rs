//! Hitachi SH-4 instruction semantics, byte lowering, and checked assembly.
//!
//! This crate covers the complete fixed-width 16-bit SH-4 CPU and FPU
//! instruction encoding profile from the SH-4 Software Manual. Byte APIs use the
//! little-endian serialization used by the imported Dreamcast consumers;
//! natural word APIs are endian-neutral. FPSCR.PR and FPSCR.SZ are explicit
//! decode inputs. Execution, pipeline timing, scheduling, and simulation are
//! deliberately excluded.

#![deny(missing_docs)]

use typed_isa_core::{InlineEncode, UnplacedEncode};

/// Stable identifier for the CPU profile implemented by this crate.
pub const PROFILE_ID: &str = env!("CARGO_PKG_NAME");

/// Halfword-aligned 32-bit SH-4 executable address.
pub type CodeLocation = u32;

mod assembler;
mod codec;
mod display;
mod encoder;
mod instruction;
mod semantics;

pub use assembler::{
    AssembledProgram, Assembler, AssemblerError, InstructionSpan, LiteralValue, PlacedInstruction,
    PlacedLiteral,
};
pub use codec::{DecodeError, DecodedWord, classify_word, decode_bytes, decode_word};
pub use encoder::{EncodeError, VerifyError, encode_bytes, encode_word, verify_placed_program};
pub use instruction::{
    BankedRegister, DoubleRegister, ExtendedDoubleRegister, FloatRegister, FpscrState,
    FpuPairRegister, FpuPrecision, FpuTransferSize, Instruction, InstructionForm, Register,
    VectorRegister,
};
pub use semantics::{
    Addressing, AnalysisPoint, Boundary, ControlFlow, FloatBank, FloatLaneBank, FpscrField,
    GeneralRegisterBank, GeneralRegisterLocation, IndirectTarget, InstructionSemantics, Location,
    MemoryLocation, Reference, SemanticError, SrField,
};

/// SH-4 profiles whose FPSCR.PR and FPSCR.SZ decode inputs are externally known.
pub trait Sh4Profile:
    typed_isa_core::TypedIsa<Instruction = Instruction, Form = InstructionForm>
{
    /// The externally known FPSCR precision and transfer-size decode state.
    const FPSCR: FpscrState;
}

/// Little-endian SH-4 profile with single precision and single-register transfers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sh4Pr0Sz0;
/// Little-endian SH-4 profile with single precision and register-pair transfers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sh4Pr0Sz1;
/// Little-endian SH-4 profile with double precision and single-register transfers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sh4Pr1Sz0;
/// Little-endian SH-4 with reserved PR=SZ=1. F-group words are rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sh4Pr1Sz1;

fn encode_profile_bytes(
    instruction: &Instruction,
    fpscr: FpscrState,
) -> Result<[u8; 2], EncodeError> {
    let bytes = encode_bytes(instruction)?;
    match decode_bytes(&bytes, fpscr) {
        Ok(decoded) if decoded == *instruction => Ok(bytes),
        _ => Err(EncodeError::FpscrStateMismatch {
            form: instruction.form(),
            fpscr,
        }),
    }
}

macro_rules! implement_profile {
    ($profile:ty, $id:expr, $fpscr:expr) => {
        impl typed_isa_core::TypedIsa for $profile {
            const PROFILE_ID: &'static str = $id;

            type Instruction = Instruction;
            type Form = InstructionForm;
            type CodeLocation = CodeLocation;
            type DecodeError = DecodeError;
            type EncodeError = EncodeError;

            fn form(instruction: &Self::Instruction) -> Result<Self::Form, Self::EncodeError> {
                encode_profile_bytes(instruction, $fpscr)?;
                Ok(instruction.form())
            }

            fn decode_one(
                source: &[u8],
                at: &Self::CodeLocation,
            ) -> Result<typed_isa_core::DecodedInstruction<Self::Instruction>, Self::DecodeError>
            {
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
                let instruction = decode_bytes(source, $fpscr)?;
                let bytes = &source[..2];
                Ok(consume(instruction, bytes))
            }

            fn encode_one(
                instruction: &Self::Instruction,
                at: &Self::CodeLocation,
            ) -> Result<typed_isa_core::InstructionBytes, Self::EncodeError> {
                Self::with_encoded(instruction, at, |bytes| {
                    typed_isa_core::InstructionBytes::new(bytes)
                        .expect("encoded SH-4 instructions are non-empty")
                })
            }
        }

        impl InlineEncode for $profile {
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

        impl UnplacedEncode for $profile {
            fn with_unplaced<R>(
                instruction: &Self::Instruction,
                consume: impl FnOnce(&[u8]) -> R,
            ) -> Result<R, Self::EncodeError> {
                Ok(consume(&encode_profile_bytes(instruction, $fpscr)?))
            }
        }

        impl Sh4Profile for $profile {
            const FPSCR: FpscrState = $fpscr;
        }

        impl typed_isa_core::StaticSemantics for $profile {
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
                semantics::semantics::<Self>(instruction, *at)
            }

            fn refine_delay_slot(
                _transfer: &Instruction,
                slot: &Instruction,
                at: &AnalysisPoint,
                _facts: &mut InstructionSemantics,
            ) -> Result<(), SemanticError> {
                if slot.is_illegal_delay_slot() {
                    return Err(SemanticError::IllegalDelaySlot {
                        location: at.location,
                    });
                }
                Ok(())
            }

            fn after_delay_slot(
                destination: AnalysisPoint,
                after: &AnalysisPoint,
            ) -> AnalysisPoint {
                AnalysisPoint {
                    location: destination.location,
                    ..*after
                }
            }

            fn storage_relation(
                left: &Self::Location,
                right: &Self::Location,
            ) -> typed_isa_core::StorageRelation {
                semantics::storage_relation(left, right)
            }
        }
    };
}

implement_profile!(
    Sh4Pr0Sz0,
    "sh4-pr0-sz0-le",
    FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single)
);
implement_profile!(
    Sh4Pr0Sz1,
    "sh4-pr0-sz1-le",
    FpscrState::new(FpuPrecision::Single, FpuTransferSize::Pair)
);
implement_profile!(
    Sh4Pr1Sz0,
    "sh4-pr1-sz0-le",
    FpscrState::new(FpuPrecision::Double, FpuTransferSize::Single)
);
implement_profile!(
    Sh4Pr1Sz1,
    "sh4-pr1-sz1-le",
    FpscrState::new(FpuPrecision::Double, FpuTransferSize::Pair)
);

impl typed_isa_core::LocatedPoint for AnalysisPoint {
    type CodeLocation = CodeLocation;

    fn code_location(&self) -> CodeLocation {
        self.location
    }
}
