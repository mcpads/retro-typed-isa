use rp2a03::{
    AddressingMode, Assembler, ControlFlow, Instruction, InstructionForm, Mnemonic, Operand,
    PROFILE_ID, decode_bytes, encode_bytes,
};
use typed_isa_core::{ControlAction, ControlTarget};

#[test]
fn public_profile_builds_checked_famicom_code() {
    assert_eq!(PROFILE_ID, "rp2a03");
    assert_eq!(InstructionForm::all().count(), 221);

    let lda = Instruction::new(
        Mnemonic::Lda,
        AddressingMode::Immediate,
        Operand::Byte(0x2A),
    )
    .unwrap();
    assert_eq!(encode_bytes(&lda).unwrap(), [0xA9, 0x2A]);
    assert_eq!(decode_bytes(&[0xA9, 0x2A]).unwrap(), lda);

    let mut assembler = Assembler::new();
    assembler.label("loop").emit(lda).emit_label_ref(
        Mnemonic::Bne,
        AddressingMode::Relative,
        "loop",
    );
    let program = assembler.assemble(0x8000).unwrap();
    assert_eq!(program.bytes(), [0xA9, 0x2A, 0xD0, 0xFC]);
    assert_eq!(program.instruction_spans()[1].offset, 2);
    assert_eq!(program.instruction_spans()[1].location, 0x8002);
    assert_eq!(
        program.instruction_spans()[1].bytes.as_slice(),
        [0xD0, 0xFC]
    );
    assert_eq!(
        program.instruction_spans()[1]
            .instruction
            .control_flow(0x8002),
        ControlFlow {
            action: ControlAction::Transfer {
                target: ControlTarget::Direct(0x8000),
            },
            fallthrough: Some(0x8004),
            delay_slot: None,
        }
    );
}

// NESdev's NMOS unofficial opcode matrix (revision 23975) assigns several
// different selectors to NOP absolute,X. Preserve each selected encoding.
#[test]
fn inline_lowering_retains_the_physical_selector() {
    use rp2a03::Rp2A03;
    use typed_isa_core::{InlineEncode, UnplacedEncode};

    for opcode in [0x1c, 0x3c, 0xfc] {
        let op = Instruction::from_opcode(opcode, Operand::Word(0x9280)).unwrap();
        let expected = [opcode, 0x80, 0x92];
        assert_eq!(encode_bytes(&op).unwrap(), expected);
        Rp2A03::with_unplaced(&op, |bytes| assert_eq!(bytes, expected)).unwrap();
        let mut output = [0x55; 4];
        assert_eq!(
            Rp2A03::encode_into(&op, &0xffff, &mut output)
                .unwrap()
                .get(),
            3
        );
        assert_eq!(output, [opcode, 0x80, 0x92, 0x55]);
    }
    let branch = Instruction::new(
        Mnemonic::Bne,
        AddressingMode::Relative,
        Operand::Relative(-128),
    )
    .unwrap();
    Rp2A03::with_encoded(&branch, &0xffff, |bytes| assert_eq!(bytes, [0xd0, 0x80])).unwrap();
}
