use z80::{
    ByteOperand, Condition, EncodeError, IndexRegister, Instruction, RotateShiftOperation,
    decode_bytes, encode_bytes,
};

#[test]
fn little_endian_addresses_and_index_displacements_lower_to_bytes() {
    assert_eq!(
        encode_bytes(&Instruction::Call(0x9234)).unwrap(),
        [0xCD, 0x34, 0x92]
    );
    assert_eq!(
        encode_bytes(&Instruction::LdIxDispImm(IndexRegister::Iy, -2, 0x7F)).unwrap(),
        [0xFD, 0x36, 0xFE, 0x7F]
    );
    assert_eq!(
        decode_bytes(&[0xFD, 0x36, 0xFE, 0x7F])
            .unwrap()
            .into_instruction(),
        Instruction::LdIxDispImm(IndexRegister::Iy, -2, 0x7F)
    );
}

#[test]
fn invalid_typed_operand_combinations_do_not_alias_other_opcodes() {
    assert!(matches!(
        encode_bytes(&Instruction::LdRR(
            ByteOperand::IndirectHl,
            ByteOperand::IndirectHl,
        )),
        Err(EncodeError::InvalidByteOperand { .. })
    ));
    assert!(matches!(
        encode_bytes(&Instruction::LdRIxDisp(
            ByteOperand::IndirectHl,
            IndexRegister::Ix,
            0,
        )),
        Err(EncodeError::InvalidByteOperand { .. })
    ));
    assert_eq!(
        encode_bytes(&Instruction::JrCond(Condition::Pe, 0)),
        Err(EncodeError::InvalidRelativeCondition {
            condition: Condition::Pe,
        })
    );
    assert_eq!(
        encode_bytes(&Instruction::Bit(8, ByteOperand::A)),
        Err(EncodeError::BitIndexOutOfRange { bit: 8 })
    );
    assert_eq!(
        encode_bytes(&Instruction::Rst(7)),
        Err(EncodeError::InvalidRestartTarget { target: 7 })
    );
}

#[test]
fn documented_rotate_set_has_no_sll_value() {
    let encoded: Vec<_> = RotateShiftOperation::ALL
        .into_iter()
        .map(|operation| encode_bytes(&Instruction::Rot(operation, ByteOperand::A)).unwrap())
        .collect();
    assert_eq!(encoded.len(), 7);
    assert!(!encoded.iter().any(|bytes| bytes == &[0xCB, 0x37]));
}

// Zilog UM0080, pp. 194 and 196. Field 10 selects the index named by
// the prefix. Unprefixed ADD HL,rr retains the ordinary pair table.
// https://www.zilog.com/docs/z80/um0080.pdf#page=208
#[test]
fn indexed_add_names_the_selected_pair() {
    use IndexRegister::{Ix, Iy};
    use z80::Register16::{Bc, De, Hl, Sp};

    for (prefix, index, text) in [
        (
            0xdd,
            Ix,
            ["ADD IX, BC", "ADD IX, DE", "ADD IX, IX", "ADD IX, SP"],
        ),
        (
            0xfd,
            Iy,
            ["ADD IY, BC", "ADD IY, DE", "ADD IY, IY", "ADD IY, SP"],
        ),
    ] {
        for ((op, pair), assembly) in [(0x09, Bc), (0x19, De), (0x29, Hl), (0x39, Sp)]
            .into_iter()
            .zip(text)
        {
            let bytes = [prefix, op];
            let expected = Instruction::AddIxRR(index, pair);
            assert_eq!(encode_bytes(&expected).unwrap(), bytes);
            assert_eq!(decode_bytes(&bytes).unwrap().into_instruction(), expected);
            assert_eq!(expected.to_string(), assembly);
        }
    }
    assert_eq!(
        decode_bytes(&[0x29])
            .unwrap()
            .into_instruction()
            .to_string(),
        "ADD HL, HL"
    );
}

// Zilog UM0080, indexed BIT and RES put the signed offset before the
// bit selector. ED-prefixed LD (nn),DE puts the address after the selector.
#[test]
fn inline_prefixed_encodings_include_the_last_field_only_on_success() {
    use typed_isa_core::{EncodeIntoError, InlineEncode, UnplacedEncode};
    use z80::{Register16, Z80};

    for (op, expected) in [
        (
            Instruction::BitIxDisp(7, IndexRegister::Iy, -128),
            [0xfd, 0xcb, 0x80, 0x7e],
        ),
        (
            Instruction::ResIxDisp(0, IndexRegister::Ix, 127),
            [0xdd, 0xcb, 0x7f, 0x86],
        ),
        (
            Instruction::LdAddrRR(0x1234, Register16::De),
            [0xed, 0x53, 0x34, 0x12],
        ),
    ] {
        assert_eq!(encode_bytes(&op).unwrap(), expected);
        Z80::with_unplaced(&op, |bytes| assert_eq!(bytes, expected)).unwrap();
        let mut output = [0; 4];
        assert_eq!(
            Z80::encode_into(&op, &0xffff, &mut output).unwrap().get(),
            4
        );
        assert_eq!(output, expected);
    }

    let bad = Instruction::BitIxDisp(8, IndexRegister::Iy, -128);
    let error = EncodeError::BitIndexOutOfRange { bit: 8 };
    assert_eq!(
        Z80::with_encoded(&bad, &0, |_| panic!("invalid BIT reached the consumer")),
        Err::<(), _>(error.clone())
    );
    let mut short = [0xaa; 3];
    assert_eq!(
        Z80::encode_unplaced_into(&bad, &mut short),
        Err(EncodeIntoError::Encode(error))
    );
    assert_eq!(short, [0xaa; 3]);
}
