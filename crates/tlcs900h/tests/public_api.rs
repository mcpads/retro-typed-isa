use tlcs900h::{
    ArithmeticOperation, BitOperation, CurrentRegister, DestinationMemoryInstruction,
    DestinationMemoryOperation, Instruction, MainInstruction, MemoryAddress, OperandSize,
    RegisterEncoding, RegisterInstruction, RegisterOperation, Tlcs900H, decode_bytes, encode_bytes,
};
use typed_isa_core::TypedIsa;

fn current(index: u8) -> CurrentRegister {
    CurrentRegister::new(index).unwrap()
}

#[test]
fn manual_code_examples_lower_to_little_endian_bytes() {
    let add_a_b = Instruction::Register(RegisterOperation {
        size: OperandSize::Byte,
        register: RegisterEncoding::Current(current(2)),
        instruction: RegisterInstruction::ArithmeticCurrent {
            operation: ArithmeticOperation::Add,
            other: current(1),
        },
    });
    assert_eq!(encode_bytes(&add_a_b).unwrap(), [0xca, 0x81]);

    let store_a = Instruction::DestinationMemory(DestinationMemoryOperation {
        destination: MemoryAddress::Direct24(0x12_3456),
        instruction: DestinationMemoryInstruction::LoadFromCurrent {
            size: OperandSize::Byte,
            source: current(1),
        },
    });
    assert_eq!(
        encode_bytes(&store_a).unwrap(),
        [0xf2, 0x56, 0x34, 0x12, 0x41]
    );
}

#[test]
fn deleted_tlcs900_modes_are_rejected_as_h_dummies() {
    assert!(decode_bytes(&[0x01]).is_err());
    assert!(decode_bytes(&[0x04]).is_err());
}

#[test]
fn load_extract_preserves_all_architecturally_ignored_filler_bytes() {
    let bytes = [0xf7, 0xaa, 0x6a, 0xbb, 0x17, 0xcc];
    let decoded = decode_bytes(&bytes).unwrap();

    assert_eq!(encode_bytes(decoded.instruction()).unwrap(), bytes);
    assert_eq!(
        decoded.into_instruction(),
        Instruction::Main(MainInstruction::LoadExtract {
            address: 0x6a,
            value: 0x17,
            filler: [0xaa, 0xbb, 0xcc],
        })
    );
}

#[test]
fn bit_operations_remain_typed_through_memory_lowering() {
    let instruction = Instruction::DestinationMemory(DestinationMemoryOperation {
        destination: MemoryAddress::CurrentIndirect(current(3)),
        instruction: DestinationMemoryInstruction::BitImmediate {
            operation: BitOperation::TestAndSet,
            bit: 5,
        },
    });

    assert_eq!(encode_bytes(&instruction).unwrap(), [0xb3, 0xad]);
    assert_eq!(
        decode_bytes(&[0xb3, 0xad]).unwrap().into_instruction(),
        instruction
    );
}

#[test]
fn shared_protocol_consumes_only_the_leading_instruction() {
    let decoded = Tlcs900H::decode_one(&[0x30, 0x34, 0x12, 0xff], &0).unwrap();

    assert_eq!(decoded.source().as_slice(), [0x30, 0x34, 0x12]);
    assert_eq!(
        Tlcs900H::encode_one(decoded.instruction(), &0)
            .unwrap()
            .as_slice(),
        decoded.source().as_slice()
    );
}

// CPU900H register and memory encoding tables. The four-byte literal
// follows a two-byte register prefix. The direct 24-bit memory address
// instead precedes the secondary opcode and a two-byte operand.
#[test]
fn inline_encoding_preserves_seven_byte_forms_and_rejects_invalid_tails() {
    use tlcs900h::{EncodeError, GeneralRegister, SourceMemoryInstruction, SourceMemoryOperation};
    use typed_isa_core::{EncodeIntoError, InlineEncode, UnplacedEncode};

    let load = Instruction::Register(RegisterOperation {
        size: OperandSize::Long,
        register: RegisterEncoding::Extended(GeneralRegister::new(0xe0).unwrap()),
        instruction: RegisterInstruction::LoadImmediate(0x1234_5678),
    });
    let store = Instruction::DestinationMemory(DestinationMemoryOperation {
        destination: MemoryAddress::Direct24(0xab_cd01),
        instruction: DestinationMemoryInstruction::LoadFromDirect16Byte(0x1234),
    });
    let add = |size, value| {
        Instruction::SourceMemory(SourceMemoryOperation {
            size,
            source: MemoryAddress::Direct24(0xab_cd01),
            instruction: SourceMemoryInstruction::ArithmeticImmediate {
                operation: ArithmeticOperation::Add,
                value,
            },
        })
    };
    for (op, expected) in [
        (load, [0xe7, 0xe0, 0x03, 0x78, 0x56, 0x34, 0x12]),
        (store, [0xf2, 0x01, 0xcd, 0xab, 0x14, 0x34, 0x12]),
        (
            add(OperandSize::Word, 0x5678),
            [0xd2, 0x01, 0xcd, 0xab, 0x38, 0x78, 0x56],
        ),
    ] {
        assert_eq!(encode_bytes(&op).unwrap(), expected);
        assert_eq!(
            Tlcs900H::encode_one(&op, &0xff_ffff).unwrap().as_slice(),
            expected
        );
        Tlcs900H::with_encoded(&op, &0xff_ffff, |bytes| assert_eq!(bytes, expected)).unwrap();
        Tlcs900H::with_unplaced(&op, |bytes| assert_eq!(bytes, expected)).unwrap();
    }
    let too_wide = add(OperandSize::Word, 0x1_0000);
    let overflow = EncodeError::ValueOutOfRange {
        field: "immediate",
        value: 0x1_0000,
        bits: 16,
    };
    assert_eq!(encode_bytes(&too_wide), Err(overflow.clone()));
    let invalid = add(OperandSize::Long, 0);
    let invalid_size = EncodeError::InvalidSize {
        form: "arithmetic operation",
        size: OperandSize::Long,
    };
    assert_eq!(encode_bytes(&invalid), Err(invalid_size.clone()));
    assert_eq!(
        Tlcs900H::with_unplaced(&invalid, |_| unreachable!()),
        Err(invalid_size)
    );

    let mut storage = [0xaa; 6];
    assert_eq!(
        Tlcs900H::with_encoded(&too_wide, &0, |_| unreachable!()),
        Err(overflow.clone())
    );
    assert_eq!(
        Tlcs900H::encode_unplaced_into(&too_wide, &mut storage),
        Err(EncodeIntoError::Encode(overflow))
    );
    assert_eq!(storage, [0xaa; 6]);
}
