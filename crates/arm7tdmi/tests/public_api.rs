use arm7tdmi::{
    AnalysisPoint, Arm7TdmiArm, Arm7TdmiThumb, ArmInstruction, Condition, DataOperation,
    EncodeError, ImmediateShift, LowRegister, Operand2, ProcessorMode, Register, RotatedImmediate,
    SemanticError, ThumbInstruction, ThumbInstructionForm, decode_arm_bytes, decode_thumb_bytes,
    encode_arm_bytes, encode_thumb_bytes,
};
use typed_isa_core::{StaticSemantics, TypedIsa};

fn register(index: u8) -> Register {
    Register::new(index).unwrap()
}

fn low(index: u8) -> LowRegister {
    LowRegister::new(index).unwrap()
}

#[test]
fn typed_arm_instructions_lower_to_little_endian_words() {
    let move_one = ArmInstruction::DataProcessing {
        condition: Condition::Always,
        operation: DataOperation::Move,
        set_flags: false,
        destination: register(0),
        first: register(0),
        second: Operand2::Immediate(RotatedImmediate::new(1, 0).unwrap()),
    };
    assert_eq!(
        encode_arm_bytes(&move_one).unwrap(),
        [0x01, 0x00, 0xa0, 0xe3]
    );
    assert_eq!(
        decode_arm_bytes(&[0x01, 0x00, 0xa0, 0xe3]).unwrap(),
        move_one
    );

    let add_shifted = ArmInstruction::DataProcessing {
        condition: Condition::Always,
        operation: DataOperation::Add,
        set_flags: false,
        destination: register(2),
        first: register(1),
        second: Operand2::Register {
            register: register(0),
            shift: ImmediateShift::LogicalLeft(2),
        },
    };
    assert_eq!(
        encode_arm_bytes(&add_shifted).unwrap(),
        [0x00, 0x21, 0x81, 0xe0]
    );
}

#[test]
fn typed_thumb_instructions_lower_to_little_endian_halfwords() {
    let move_one = ThumbInstruction::Immediate {
        operation: arm7tdmi::ThumbImmediateOperation::Move,
        register: low(0),
        immediate: 1,
    };
    assert_eq!(encode_thumb_bytes(&move_one).unwrap(), [0x01, 0x20]);
    assert_eq!(decode_thumb_bytes(&[0x01, 0x20]).unwrap(), move_one);

    let branch_exchange = ThumbInstruction::BranchExchange {
        source: Register::LINK,
    };
    assert_eq!(encode_thumb_bytes(&branch_exchange).unwrap(), [0x70, 0x47]);
}

// ARM7TDMI Thumb instruction set §5.19. BL has a signed high half
// in units of 4096 bytes followed by an unsigned low half in units of 2.
#[test]
fn thumb_bl_keeps_the_high_half_first_across_the_low_field_carry() {
    for (displacement, bytes) in [
        (-4_194_304, [0x00, 0xf4, 0x00, 0xf8]),
        (-2, [0xff, 0xf7, 0xff, 0xff]),
        (4_094, [0x00, 0xf0, 0xff, 0xff]),
        (4_096, [0x01, 0xf0, 0x00, 0xf8]),
        (4_194_302, [0xff, 0xf3, 0xff, 0xff]),
    ] {
        let op = ThumbInstruction::BranchLink { displacement };
        assert_eq!(
            Arm7TdmiThumb::form(&op),
            Ok(ThumbInstructionForm::BranchLink)
        );
        assert_eq!(encode_thumb_bytes(&op).unwrap(), bytes);
        assert_eq!(decode_thumb_bytes(&bytes).unwrap(), op);
        let placed = Arm7TdmiThumb::encode_one(&op, &0x0800_0002).unwrap();
        assert_eq!(placed.as_slice(), bytes);
    }
}

// Raw and placed errors have different precedence. An analysis point
// in the right state still requires an encodable instruction.
#[test]
fn thumb_bl_rejects_invalid_displacements_before_producing_facts() {
    let field = "Thumb BL displacement";
    let point = AnalysisPoint::thumb(1, ProcessorMode::System);
    for (displacement, error) in [
        (
            4_194_305,
            EncodeError::UnalignedField {
                field,
                value: 4_194_305,
                alignment: 2,
            },
        ),
        (
            4_194_304,
            EncodeError::FieldOutOfRange {
                field,
                value: 4_194_304,
                maximum: 4_194_302,
            },
        ),
    ] {
        let op = ThumbInstruction::BranchLink { displacement };
        assert_eq!(Arm7TdmiThumb::form(&op), Err(error));
        assert_eq!(encode_thumb_bytes(&op), Err(error));
        assert_eq!(
            Arm7TdmiThumb::semantics(&op, &point).unwrap_err(),
            SemanticError::Encode(error)
        );
        assert_eq!(
            Arm7TdmiThumb::encode_one(&op, &point.location),
            Err(EncodeError::UnalignedAddress {
                location: 1,
                alignment: 2
            })
        );
    }
}

#[test]
fn protocol_profiles_consume_only_the_leading_instruction() {
    let arm = Arm7TdmiArm::decode_one(&[0x01, 0x00, 0xa0, 0xe3, 0xaa], &0x0800_0000).unwrap();
    assert_eq!(arm.source().as_slice(), [0x01, 0x00, 0xa0, 0xe3]);

    let thumb = Arm7TdmiThumb::decode_one(&[0x01, 0x20, 0xaa], &0x0800_0000).unwrap();
    assert_eq!(thumb.source().as_slice(), [0x01, 0x20]);
}

#[test]
fn arm_and_thumb_profile_identity_is_explicit() {
    assert_eq!(Arm7TdmiArm::PROFILE_ID, "arm7tdmi-arm-le");
    assert_eq!(Arm7TdmiThumb::PROFILE_ID, "arm7tdmi-thumb-le");
}
