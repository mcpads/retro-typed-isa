//! Toshiba CPU900H-43, -90 and -158. LDAR has a dedicated five-byte
//! format even though its address is relative to the end of the displacement.

use tlcs900h::{
    AnalysisPoint, Assembler, AssemblerError, Condition, CurrentRegister, DecodeError,
    DestinationMemoryInstruction, DestinationMemoryOperation, EncodeError, Instruction, Location,
    MemoryAddress, OperandSize, Reference, RegisterLocation, SemanticError,
    SourceMemoryInstruction, SourceMemoryOperation, Tlcs900H, decode_bytes,
};
use typed_isa_core::{
    AccessKind, AccessOccurrence, LocationAccess, ReferenceKind, StaticReference, StaticSemantics,
    TypedIsa,
};

#[test]
fn ldar_register_selector_controls_width_but_not_the_reference_base() {
    let at = AnalysisPoint::with_current_bank(0x1000, 1);
    // CPU900H-90 gives the long XIX example F3 13 41 13 34 -> 2345h.
    for (base, size) in [(0x20, OperandSize::Word), (0x30, OperandSize::Long)] {
        for index in 0..8 {
            let bytes = [0xf3, 0x13, 0x41, 0x13, base + index, 0x00];
            let decoded = Tlcs900H::decode_one(&bytes, &at.location).unwrap();
            let instruction = decoded.instruction();
            assert_eq!(decoded.source().as_slice(), &bytes[..5]);
            assert_eq!(
                Tlcs900H::encode_one(instruction, &at.location)
                    .unwrap()
                    .as_slice(),
                &bytes[..5]
            );
            let register = CurrentRegister::new(index).unwrap();
            assert_eq!(
                *instruction,
                Instruction::DestinationMemory(DestinationMemoryOperation {
                    destination: MemoryAddress::PcRelative(0x1341),
                    instruction: if base == 0x20 {
                        DestinationMemoryInstruction::LoadAddressWord(register)
                    } else {
                        DestinationMemoryInstruction::LoadAddressLong(register)
                    },
                })
            );
            let facts = Tlcs900H::semantics(instruction, &at).unwrap();
            assert_eq!(
                facts.location_accesses,
                [LocationAccess {
                    location: Location::Register(RegisterLocation::Current {
                        bank: at.current_bank,
                        register,
                        size,
                    }),
                    kind: AccessKind::Write,
                    occurrence: AccessOccurrence::Always,
                }]
            );
            assert_eq!(
                facts.static_references,
                [StaticReference {
                    target: Reference::Address(0x2345),
                    kind: ReferenceKind::Address,
                    occurrence: AccessOccurrence::Always,
                }]
            );
            assert_eq!(
                facts.control_flow.fallthrough,
                Some(AnalysisPoint::with_current_bank(0x1005, 1))
            );
        }
    }
}

#[test]
fn ldar_adds_a_signed_displacement_in_the_24_bit_program_space() {
    for (start, lo, hi, address, next) in [
        (0x00_0000, 0xfb, 0xff, 0xff_ffff, 0x00_0005),
        (0x00_8000, 0x00, 0x80, 0x00_0004, 0x00_8005),
        (0xff_8000, 0xff, 0x7f, 0x00_0003, 0xff_8005),
        (0xff_fffb, 0x00, 0x00, 0xff_ffff, 0x00_0000),
    ] {
        let decoded = decode_bytes(&[0xf3, 0x13, lo, hi, 0x34]).unwrap();
        let facts = Tlcs900H::semantics(decoded.instruction(), &AnalysisPoint::new(start)).unwrap();
        assert_eq!(
            facts.static_references[0].target,
            Reference::Address(address)
        );
        assert_eq!(
            facts.control_flow.fallthrough,
            Some(AnalysisPoint::new(next))
        );
    }
}

#[test]
fn an_incomplete_ldar_is_distinct_from_an_undefined_extension_or_selector() {
    let example = [0xf3, 0x13, 0x41, 0x13, 0x34];
    for end in 1..5 {
        assert!(matches!(
            decode_bytes(&example[..end]),
            Err(DecodeError::UnexpectedEnd { .. })
        ));
    }
    for source in [0xc3, 0xd3, 0xe3] {
        assert!(matches!(
            decode_bytes(&[source, 0x13]),
            Err(DecodeError::ReservedAddressingExtension { extension: 0x13 })
        ));
    }
    // 00 would require an immediate for an ordinary destination. Here
    // the selector itself is invalid regardless of any following data.
    assert!(matches!(
        decode_bytes(&[0xf3, 0x13, 0, 0, 0]),
        Err(DecodeError::ReservedSecondaryOpcode {
            primary: 0xf3,
            secondary: 0
        })
    ));
}

#[test]
fn other_typed_instructions_cannot_use_relative_addressing() {
    let address = MemoryAddress::PcRelative(4);
    let destination = |instruction| {
        Instruction::DestinationMemory(DestinationMemoryOperation {
            destination: address,
            instruction,
        })
    };
    for instruction in [
        Instruction::SourceMemory(SourceMemoryOperation {
            size: OperandSize::Word,
            source: address,
            instruction: SourceMemoryInstruction::Push,
        }),
        destination(DestinationMemoryInstruction::Jump(Condition::True)),
        destination(DestinationMemoryInstruction::Call(Condition::False)),
        destination(DestinationMemoryInstruction::LoadImmediateByte(0x12)),
    ] {
        assert_eq!(
            Tlcs900H::form(&instruction),
            Err(EncodeError::InvalidAddressingMode)
        );
        assert_eq!(
            Tlcs900H::encode_one(&instruction, &0x1000),
            Err(EncodeError::InvalidAddressingMode)
        );
        assert_eq!(
            Tlcs900H::semantics(&instruction, &AnalysisPoint::new(0x1000)),
            Err(SemanticError::Encode(EncodeError::InvalidAddressingMode))
        );
        assert!(matches!(
            Assembler::new().emit(instruction).assemble(0x1000),
            Err(AssemblerError::Encode(EncodeError::InvalidAddressingMode))
        ));
    }
}
