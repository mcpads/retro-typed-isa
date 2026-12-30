use sm83::{
    Assembler, BitIndex, ByteOperand, Condition, Instruction, PROFILE_ID, Register16, Sm83,
    decode_bytes, encode_bytes,
};
use typed_isa_core::TypedIsa;

#[test]
fn consumer_can_generate_and_verify_sm83_code() {
    assert_eq!(PROFILE_ID, "sm83");

    let instruction = Instruction::Load16Immediate(Register16::Hl, 0xc000);
    assert_eq!(encode_bytes(&instruction).unwrap(), [0x21, 0x00, 0xc0]);
    assert_eq!(
        decode_bytes(&[0x21, 0x00, 0xc0])
            .unwrap()
            .into_instruction(),
        instruction
    );

    let mut assembler = Assembler::new();
    assembler
        .label("loop")
        .emit(instruction)
        .emit(Instruction::Increment8(ByteOperand::IndirectHl))
        .emit(Instruction::Bit(BitIndex::B7, ByteOperand::IndirectHl))
        .jump_relative_if(Condition::Nz, "loop");

    assert_eq!(
        assembler.assemble(0x4000).unwrap().bytes(),
        [0x21, 0x00, 0xc0, 0x34, 0xcb, 0x7e, 0x20, 0xf8]
    );
}

#[test]
fn shared_protocol_decodes_only_the_leading_instruction() {
    let decoded = Sm83::decode_one(&[0x21, 0x00, 0xc0, 0x00], &0x4000).unwrap();

    assert_eq!(decoded.source().as_slice(), [0x21, 0x00, 0xc0]);
    assert_eq!(
        decoded.instruction(),
        &Instruction::Load16Immediate(Register16::Hl, 0xc000)
    );
    assert_eq!(
        Sm83::encode_one(decoded.instruction(), &0x4000)
            .unwrap()
            .as_slice(),
        decoded.source().as_slice()
    );
}

// Pan Docs, CPU Instruction Set, block 1. A raw-byte census alone
// cannot find invalid typed instructions that alias valid selectors.
#[test]
fn the_indirect_pair_is_halt_only_on_every_load_entry_point() {
    use ByteOperand::*;
    use sm83::{AssemblerError, EncodeError::IndirectLoadPair};
    use typed_isa_core::StaticSemantics;
    let fields = [B, C, D, E, H, L, IndirectHl, A];
    for (destination, &dst) in fields.iter().enumerate() {
        for (source, &src) in fields.iter().enumerate() {
            let op = Instruction::Load8(dst, src);
            let selector = 0x40 + 8 * destination as u8 + source as u8;
            let decoded = decode_bytes(&[selector]).unwrap().into_instruction();
            if selector == 0x76 {
                assert_eq!(decoded, Instruction::Halt);
                assert_eq!(op.form(), Err(IndirectLoadPair));
                assert_eq!(Sm83::form(&op), Err(IndirectLoadPair));
                assert_eq!(encode_bytes(&op), Err(IndirectLoadPair));
                assert_eq!(Sm83::encode_one(&op, &0x4000), Err(IndirectLoadPair));
                assert_eq!(Sm83::semantics(&op, &0x4000), Err(IndirectLoadPair));
                assert!(matches!(
                    Assembler::new()
                        .emit_all([Instruction::Nop, op])
                        .assemble(0x4000),
                    Err(AssemblerError::Encode {
                        offset: 1,
                        source: IndirectLoadPair
                    })
                ));
            } else {
                assert_eq!(decoded, op);
                assert_eq!(encode_bytes(&op).unwrap(), [selector]);
                assert!(Sm83::semantics(&op, &0x4000).is_ok());
            }
        }
    }
}

// Pan Docs CPU Instruction Set, blocks 0 and 1 and the CB prefix.
#[test]
fn inline_lowering_checks_operands_before_exposing_or_copying_bytes() {
    use sm83::EncodeError::IndirectLoadPair;
    use typed_isa_core::{EncodeIntoError, InlineEncode, UnplacedEncode};

    let mut output = [0x55; 3];
    let invalid = Instruction::Load8(ByteOperand::IndirectHl, ByteOperand::IndirectHl);
    assert_eq!(
        Sm83::with_unplaced(&invalid, |_| panic!("invalid LD reached the consumer")),
        Err::<(), _>(IndirectLoadPair)
    );
    assert_eq!(
        Sm83::encode_into(&invalid, &0xffff, &mut output),
        Err(EncodeIntoError::Encode(IndirectLoadPair))
    );
    assert_eq!(output, [0x55; 3]);
    for (op, bytes) in [
        (Instruction::Stop, &[0x10, 0x00][..]),
        (
            Instruction::Bit(BitIndex::B7, ByteOperand::IndirectHl),
            &[0xcb, 0x7e],
        ),
        (
            Instruction::Load16Immediate(Register16::Hl, 0x83fe),
            &[0x21, 0xfe, 0x83],
        ),
    ] {
        assert_eq!(encode_bytes(&op).unwrap(), bytes);
        Sm83::with_encoded(&op, &0xffff, |actual| assert_eq!(actual, bytes)).unwrap();
        let used = Sm83::encode_unplaced_into(&op, &mut output).unwrap().get();
        assert_eq!(&output[..used], bytes);
    }
}
