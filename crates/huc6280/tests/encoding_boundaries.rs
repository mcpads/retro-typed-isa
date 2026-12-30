use huc6280::{
    AddressingMode, AnalysisPoint, Boundary, DecodeError, EncodeError, HuC6280, IndirectTarget,
    Instruction, Mnemonic, Operand, PointerAddress, TState, decode_bytes, encode_bytes,
    format_bytes, format_instruction, instruction_form,
};
use typed_isa_core::{ControlAction, ControlBoundary, ControlTarget, StaticSemantics};

#[test]
fn every_multibyte_opcode_rejects_each_truncated_prefix() {
    let padded = [0u8; 7];
    for opcode in 0..=u8::MAX {
        let Some(form) = instruction_form(opcode) else {
            continue;
        };
        let expected = form.encoded_len();
        for found in 1..expected {
            let mut bytes = padded;
            bytes[0] = opcode;
            assert_eq!(
                decode_bytes(&bytes[..found]),
                Err(DecodeError::Truncated {
                    opcode,
                    expected,
                    found,
                }),
                "opcode {opcode:#04x}, prefix length {found}"
            );
        }
    }
}

#[test]
fn brk_is_one_encoded_byte_but_reports_interrupt_flow() {
    let instruction = decode_bytes(&[0x00]).unwrap();
    assert_eq!(instruction.encoded_len(), 1);
    assert_eq!(encode_bytes(&instruction).unwrap(), [0x00]);
    assert_eq!(instruction.fallthrough_location(0xFFFF), 0x0000);
    assert!(matches!(
        HuC6280::semantics(&instruction, &AnalysisPoint::new(0x8000, TState::Clear))
            .unwrap()
            .control_flow
            .action,
        ControlAction::Boundary(ControlBoundary::Trap {
            kind: Boundary::Break,
            ..
        })
    ));
}

#[test]
fn operand_shape_and_unknown_forms_fail_closed() {
    assert!(matches!(
        Instruction::new(
            Mnemonic::Lda,
            AddressingMode::Immediate,
            Operand::Word(0x1234)
        ),
        Err(EncodeError::OperandMismatch { .. })
    ));
    assert_eq!(
        Instruction::new(Mnemonic::Lda, AddressingMode::Implied, Operand::None),
        Err(EncodeError::UnknownEncoding {
            mnemonic: Mnemonic::Lda,
            mode: AddressingMode::Implied,
        })
    );
    assert_eq!(
        Instruction::new(
            Mnemonic::Rmb { bit: 8 },
            AddressingMode::ZeroPage,
            Operand::Byte(0x10),
        ),
        Err(EncodeError::InvalidBitIndex { bit: 8 })
    );
}

#[test]
fn long_and_special_forms_lower_in_documented_byte_order() {
    let transfer = Instruction::new(
        Mnemonic::Tii,
        AddressingMode::BlockTransfer,
        Operand::BlockTransfer {
            source: 0x1234,
            destination: 0xABCD,
            length: 0x0080,
        },
    )
    .unwrap();
    assert_eq!(
        encode_bytes(&transfer).unwrap(),
        [0x73, 0x34, 0x12, 0xCD, 0xAB, 0x80, 0x00]
    );

    let tst = Instruction::new(
        Mnemonic::Tst,
        AddressingMode::ImmediateAbsoluteX,
        Operand::ImmediateAbsolute {
            immediate: 0xF0,
            address: 0x2468,
        },
    )
    .unwrap();
    assert_eq!(encode_bytes(&tst).unwrap(), [0xB3, 0xF0, 0x68, 0x24]);
}

#[test]
fn placement_derived_control_flow_uses_wrapping_16_bit_addresses() {
    let conditional = Instruction::new(
        Mnemonic::Bne,
        AddressingMode::Relative,
        Operand::Relative(-4),
    )
    .unwrap();
    let conditional_flow =
        HuC6280::semantics(&conditional, &AnalysisPoint::new(0x0001, TState::Set))
            .unwrap()
            .control_flow;
    assert_eq!(
        conditional_flow.action,
        ControlAction::Transfer {
            target: ControlTarget::Direct(AnalysisPoint::new(0xFFFF, TState::Clear)),
        }
    );
    assert_eq!(
        conditional_flow.fallthrough,
        Some(AnalysisPoint::new(0x0003, TState::Clear))
    );

    let call = Instruction::new(
        Mnemonic::Bsr,
        AddressingMode::Relative,
        Operand::Relative(0x20),
    )
    .unwrap();
    assert_eq!(
        HuC6280::semantics(&call, &AnalysisPoint::new(0xFFF0, TState::Clear))
            .unwrap()
            .control_flow
            .action,
        ControlAction::LinkedTransfer {
            target: ControlTarget::Direct(AnalysisPoint::new(0x0012, TState::Clear)),
            return_site: AnalysisPoint::new(0xFFF2, TState::Clear),
        }
    );

    let indirect = Instruction::new(
        Mnemonic::Jmp,
        AddressingMode::AbsoluteIndirect,
        Operand::Word(0x1234),
    )
    .unwrap();
    assert_eq!(
        HuC6280::semantics(&indirect, &AnalysisPoint::new(0x8000, TState::Clear))
            .unwrap()
            .control_flow
            .action,
        ControlAction::Transfer {
            target: ControlTarget::Indirect(IndirectTarget::JumpPointer(
                PointerAddress::Absolute {
                    base: 0x1234,
                    indexed_by_x: false,
                }
            )),
        }
    );
}

#[test]
fn display_uses_pceas_style_without_affecting_encoding() {
    let instruction = decode_bytes(&[0xAF, 0x42, 0xFC]).unwrap();
    assert_eq!(format_instruction(instruction, 0x8000), "BBS2 $42,$7FFF");
    assert_eq!(format_bytes(&[0xAF, 0x42, 0xFC], 7), "AF 42 FC            ");
}

// Hudson HuC6280 software manual, TII transfers three little-endian words.
// A count of zero occupies the entire encoded count field.
#[test]
fn inline_block_transfer_never_exposes_a_partial_count() {
    use typed_isa_core::{EncodeIntoError, InlineEncode, UnplacedEncode};

    let transfer = Instruction::new(
        Mnemonic::Tii,
        AddressingMode::BlockTransfer,
        Operand::BlockTransfer {
            source: 0x1234,
            destination: 0xabcd,
            length: 0,
        },
    )
    .unwrap();
    let expected = [0x73, 0x34, 0x12, 0xcd, 0xab, 0, 0];
    assert_eq!(encode_bytes(&transfer).unwrap(), expected);
    HuC6280::with_unplaced(&transfer, |bytes| assert_eq!(bytes, expected)).unwrap();
    let mut out = [0xa5; 8];
    assert_eq!(
        HuC6280::encode_into(&transfer, &0xffff, &mut out[..6]),
        Err(EncodeIntoError::BufferTooSmall {
            needed: 7,
            available: 6
        })
    );
    assert_eq!(out, [0xa5; 8]);
    assert_eq!(
        HuC6280::encode_into(&transfer, &0xffff, &mut out)
            .unwrap()
            .get(),
        7
    );
    assert_eq!(out[..7], expected);
    assert_eq!(out[7], 0xa5);
}
