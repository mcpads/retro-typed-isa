use typed_isa_core::TypedIsa;
use v30::{DecodeError, Instruction, PROFILE_ID, Prefix, Register16, decode_bytes, encode_bytes};

#[test]
fn profile_and_common_byte_api_are_stable() {
    assert_eq!(PROFILE_ID, "v30");

    let instruction = Instruction::Mov {
        dest: v30::Operand::Reg16(Register16::BX),
        src: v30::Operand::Reg16(Register16::AX),
    };
    let bytes = encode_bytes(&instruction).unwrap();
    assert_eq!(bytes, [0x89, 0xc3]);
    assert_eq!(decode_bytes(&bytes).unwrap().instruction, instruction);
}

#[test]
fn static_decode_preserves_prefix_order_but_raw_bytes_are_not_executable() {
    let decoded = decode_bytes(&[0x26, 0xf3, 0xa4]).unwrap();
    assert_eq!(
        decoded.prefixes.as_slice(),
        [Prefix::Segment(v30::SegmentRegister::ES), Prefix::Rep]
    );
    assert!(matches!(
        encode_bytes(&Instruction::Unknown { raw: vec![0x66] }),
        Err(v30::EncodeError::RawBytesNotExecutable)
    ));
    assert_eq!(
        decode_bytes(&[0x66]),
        Err(DecodeError::Truncated { needed: 2, got: 1 })
    );
    assert_eq!(
        decode_bytes(&[0x0f]),
        Err(DecodeError::Truncated { needed: 2, got: 1 })
    );
    assert_eq!(
        decode_bytes(&[0xf3]),
        Err(DecodeError::Truncated { needed: 2, got: 1 })
    );
    assert!(matches!(
        decode_bytes(&[0x0f, 0x00]),
        Err(DecodeError::ReservedSelector { opcode: 0x0f })
    ));
}

#[test]
fn brkem_is_decoded_as_a_native_static_boundary() {
    let decoded = decode_bytes(&[0x0f, 0xff, 0x80]).unwrap();
    assert_eq!(decoded.byte_len, 3);
    assert_eq!(decoded.instruction, Instruction::Brkem { vector: 0x80 });
    assert_eq!(
        encode_bytes(&decoded.instruction).unwrap(),
        [0x0f, 0xff, 0x80]
    );
}

#[test]
fn raw_bytes_cannot_hide_inside_a_typed_prefix() {
    let instruction = Instruction::BusLock(Box::new(Instruction::Unknown { raw: vec![0x90] }));
    assert_eq!(
        encode_bytes(&instruction),
        Err(v30::EncodeError::RawBytesNotExecutable)
    );
}

#[test]
fn shared_protocol_rejects_raw_values_before_form_or_byte_lowering() {
    let instruction = Instruction::Unknown { raw: vec![0x90] };
    assert_eq!(
        v30::V30::form(&instruction),
        Err(v30::EncodeError::RawBytesNotExecutable)
    );
    assert_eq!(
        v30::V30::encode_one(&instruction, &v30::CodeLocation { seg: 0, off: 0 }),
        Err(v30::EncodeError::RawBytesNotExecutable)
    );
}

#[test]
fn typed_prefixes_must_use_canonical_semantic_order() {
    let reversed = Instruction::Rep(Box::new(Instruction::BusLock(Box::new(Instruction::Movsb))));
    assert_eq!(
        encode_bytes(&reversed),
        Err(v30::EncodeError::InvalidInstruction)
    );

    let duplicate =
        Instruction::BusLock(Box::new(Instruction::BusLock(Box::new(Instruction::Nop))));
    assert_eq!(
        encode_bytes(&duplicate),
        Err(v30::EncodeError::InvalidInstruction)
    );
}

#[test]
fn physical_prefixes_survive_shadowing_in_both_source_views() {
    use v30::{CodeLocation, SegmentRegister as S, V30};
    // SS, ES, REPNE, REP, MOVSB. Each last override is effective.
    // The NOP belongs to the next instruction.
    let input = [0x36, 0x26, 0xf2, 0xf3, 0xa4, 0x90];
    let pc = CodeLocation {
        seg: 0x100,
        off: 0x200,
    };
    let expected = Instruction::SegmentOverride {
        segment: S::ES,
        instruction: Box::new(Instruction::Rep(Box::new(Instruction::Movsb))),
    };
    let parsed = decode_bytes(&input).unwrap();
    assert_eq!(parsed.instruction, expected);
    assert_eq!(parsed.source_bytes(), &input[..5]);
    assert_eq!(
        parsed.prefixes.as_slice(),
        &[
            Prefix::Segment(S::SS),
            Prefix::Segment(S::ES),
            Prefix::Repne,
            Prefix::Rep,
        ]
    );
    let owned = V30::decode_one(&input, &pc).unwrap();
    assert_eq!(owned.instruction(), &expected);
    assert_eq!(owned.source().as_slice(), &input[..5]);
    V30::with_decoded(&input, &pc, |op, source| {
        assert_eq!(op, expected);
        assert_eq!(source, &input[..5]);
        assert!(std::ptr::eq(source.as_ptr(), input.as_ptr()));
    })
    .unwrap();
    assert_eq!(encode_bytes(&expected).unwrap(), [0x26, 0xf3, 0xa4]);
}
