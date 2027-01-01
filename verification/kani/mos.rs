//! MOS MCS6500 Programming Manual, Appendix D. These four selectors
//! cover the distinct operand layouts in the RP2A03 byte API.
use rp2a03::{AddressingMode, Instruction, Mnemonic, Operand, Rp2A03, encode_bytes};
use typed_isa_core::{InlineEncode, TypedIsa, UnplacedEncode};

fn layout(wire: &[u8], mnemonic: Mnemonic, mode: AddressingMode, operand: Operand) {
    let op = Instruction::from_opcode(wire[0], operand).unwrap();
    assert_eq!(op.mnemonic(), mnemonic);
    assert_eq!(op.addressing_mode(), mode);
    assert_eq!(op.operand(), operand);
    assert_eq!(encode_bytes(&op).unwrap().as_slice(), wire);
    assert_eq!(Rp2A03::encode_one(&op, &0x8000).unwrap().as_slice(), wire);
    assert!(Rp2A03::with_encoded(&op, &0x8000, |bytes| bytes == wire).unwrap());
    assert!(Rp2A03::with_unplaced(&op, |bytes| bytes == wire).unwrap());
    assert!(Rp2A03::with_decoded(wire, &0x8000, |i, bytes| i == op && bytes == wire).unwrap());
}

#[kani::proof]
#[kani::unwind(5)]
fn operand_widths() {
    let value: u8 = kani::any();
    let address: u16 = kani::any();
    let offset: i8 = kani::any();
    layout(
        &[0xea],
        Mnemonic::Nop,
        AddressingMode::Implied,
        Operand::None,
    );
    layout(
        &[0xa9, value],
        Mnemonic::Lda,
        AddressingMode::Immediate,
        Operand::Byte(value),
    );
    layout(
        &[0xad, (address % 256) as u8, (address / 256) as u8],
        Mnemonic::Lda,
        AddressingMode::Absolute,
        Operand::Word(address),
    );
    layout(
        &[0xd0, offset as u8],
        Mnemonic::Bne,
        AddressingMode::Relative,
        Operand::Relative(offset),
    );
}
