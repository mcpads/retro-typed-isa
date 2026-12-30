use w65c816::{
    AddressingMode, Assembler, CpuMode, Instruction, Mnemonic, Operand, PROFILE_ID, WidthState,
    disassemble_linear, encode_bytes,
};

use typed_isa_core::TypedIsa;

#[test]
fn consumer_can_verify_width_sensitive_program() {
    assert_eq!(PROFILE_ID, "w65c816");

    let mut program = Assembler::new();
    program
        .emit(Instruction::new(
            Mnemonic::Rep,
            AddressingMode::ImmediateByte,
            Operand::Byte(0x20),
        ))
        .emit(Instruction::new(
            Mnemonic::Lda,
            AddressingMode::Immediate,
            Operand::Word(0x1234),
        ))
        .emit(Instruction::new(
            Mnemonic::Sep,
            AddressingMode::ImmediateByte,
            Operand::Byte(0x20),
        ))
        .emit(Instruction::new(
            Mnemonic::Lda,
            AddressingMode::Immediate,
            Operand::Byte(0x56),
        ));

    let origin = w65c816::CodeLocation::new(0x80, 0x8000);
    let assembled = program
        .assemble(origin, CpuMode::NATIVE_M8_X8)
        .expect("typed program should assemble and verify");
    assert_eq!(assembled.origin(), origin);
    assert_eq!(assembled.instruction_spans()[0].location, origin);
    assert_eq!(
        assembled.instruction_spans()[1].location,
        w65c816::CodeLocation::new(0x80, 0x8002)
    );
    assert_eq!(assembled.instruction_spans()[1].offset, 2);
    assert_eq!(
        assembled.instruction_spans()[1].bytes.as_slice(),
        [0xA9, 0x34, 0x12]
    );
    assert_eq!(
        assembled.instruction_width_states()[1].widths,
        WidthState::M16_X8
    );
    assert_eq!(
        assembled.instruction_spans()[1].instruction.form(),
        w65c816::InstructionForm::new(Mnemonic::Lda, AddressingMode::Immediate)
    );
    assert_eq!(
        assembled.bytes(),
        [0xC2, 0x20, 0xA9, 0x34, 0x12, 0xE2, 0x20, 0xA9, 0x56]
    );
    assert_eq!(
        encode_bytes(
            &assembled.instruction_spans()[1].instruction,
            WidthState::M16_X8
        )
        .unwrap(),
        [0xA9, 0x34, 0x12]
    );

    let disassembly = disassemble_linear(assembled.bytes(), origin, CpuMode::NATIVE_M8_X8)
        .expect("assembled bytes should decode under the same CPU mode");
    assert_eq!(disassembly.final_mode, Some(CpuMode::NATIVE_M8_X8));
    assert_eq!(
        disassembly.instructions[1].mode_before.widths(),
        WidthState::M16_X8
    );
    assert_eq!(
        disassembly.instructions[3].mode_before.widths(),
        WidthState::M8_X8
    );
}

#[test]
fn shared_protocol_keeps_width_state_in_the_profile() {
    let instruction = Instruction::new(
        Mnemonic::Lda,
        AddressingMode::Immediate,
        Operand::Word(0x1234),
    );

    let at = w65c816::CodeLocation::new(0, 0);
    let encoded = w65c816::W65C816M16X8::encode_one(&instruction, &at).unwrap();
    assert_eq!(encoded.as_slice(), [0xa9, 0x34, 0x12]);
    assert!(w65c816::W65C816M8X8::encode_one(&instruction, &at).is_err());

    let decoded = w65c816::W65C816M16X8::decode_one(encoded.as_slice(), &at).unwrap();
    assert_eq!(decoded.instruction(), &instruction);
    assert_eq!(decoded.source().as_slice(), encoded.as_slice());
}

// WDC W65C816S Table 5-4. LDA #imm follows M, LDX #imm follows X.
// JSL carries a full 24-bit address regardless of either width.
#[test]
fn inline_encoding_uses_both_width_flags_and_rejects_lost_bank_bits() {
    use typed_isa_core::{EncodeIntoError, InlineEncode, UnplacedEncode};
    use w65c816::{
        CodeLocation, EncodeError, W65C816M8X8, W65C816M8X16, W65C816M16X8, W65C816M16X16,
    };
    fn immediate<P>(mnemonic: Mnemonic, opcode: u8, wide: bool)
    where
        P: UnplacedEncode<
                Instruction = Instruction,
                CodeLocation = CodeLocation,
                EncodeError = EncodeError,
            >,
    {
        let pc = CodeLocation::new(0x80, 0x8000);
        for (operand, expected) in [
            (Operand::Byte(0x34), &[opcode, 0x34][..]),
            (Operand::Word(0x1234), &[opcode, 0x34, 0x12]),
        ] {
            let instruction = Instruction::new(mnemonic, AddressingMode::Immediate, operand);
            if wide == matches!(instruction.operand, Operand::Word(_)) {
                assert_eq!(
                    P::encode_one(&instruction, &pc).unwrap().as_slice(),
                    expected
                );
                P::with_unplaced(&instruction, |bytes| assert_eq!(bytes, expected)).unwrap();
                let mut output = [0xa5; 4];
                let n = P::encode_into(&instruction, &pc, &mut output)
                    .unwrap()
                    .get();
                assert_eq!(&output[..n], expected);
                assert_eq!(output[n], 0xa5);
            } else {
                assert!(matches!(
                    P::encode_into(&instruction, &pc, &mut []),
                    Err(EncodeIntoError::Encode(EncodeError::OperandMismatch { .. }))
                ));
            }
        }
    }
    immediate::<W65C816M8X8>(Mnemonic::Lda, 0xa9, false);
    immediate::<W65C816M8X8>(Mnemonic::Ldx, 0xa2, false);
    immediate::<W65C816M8X16>(Mnemonic::Lda, 0xa9, false);
    immediate::<W65C816M8X16>(Mnemonic::Ldx, 0xa2, true);
    immediate::<W65C816M16X8>(Mnemonic::Lda, 0xa9, true);
    immediate::<W65C816M16X8>(Mnemonic::Ldx, 0xa2, false);
    immediate::<W65C816M16X16>(Mnemonic::Lda, 0xa9, true);
    immediate::<W65C816M16X16>(Mnemonic::Ldx, 0xa2, true);

    let call = |value| {
        Instruction::new(
            Mnemonic::Jsl,
            AddressingMode::AbsoluteLong,
            Operand::Long(value),
        )
    };
    let at = CodeLocation::new(0x80, 0x8000);
    let mut output = [0; 4];
    W65C816M8X8::encode_into(&call(0xfe9876), &at, &mut output).unwrap();
    assert_eq!(output, [0x22, 0x76, 0x98, 0xfe]);
    assert_eq!(
        W65C816M8X8::encode_into(&call(0x1000000), &at, &mut output),
        Err(EncodeIntoError::Encode(EncodeError::LongOperandOutOfRange(
            0x1000000
        )))
    );
    assert_eq!(output, [0x22, 0x76, 0x98, 0xfe]);
}
