//! WDC W65C816S Tables 5-4 and 5-5, §§7.8.3 and 7.10.
//! Vary all flags, including those unrelated to the width bits.
//! A suffix NOP exposes both short and long reads at the next opcode.
use w65c816::{
    AddressingMode::{Immediate, ImmediateByte, Implied},
    Assembler, AssemblerError, CodeLocation, CpuMode as Mode, DisassemblyError, Instruction,
    Mnemonic::*,
    Operand as O, disassemble_linear,
};

const MODES: [Mode; 5] = [
    Mode::NATIVE_M16_X16,
    Mode::NATIVE_M16_X8,
    Mode::NATIVE_M8_X16,
    Mode::NATIVE_M8_X8,
    Mode::Emulation,
];
const AT: CodeLocation = CodeLocation::new(0x81, 0xfff9);

#[test]
fn each_status_mask_before_each_variable_immediate() {
    for (entry, initial) in MODES.into_iter().enumerate() {
        for (code, operation) in [(0xc2, Rep), (0xe2, Sep)] {
            for mask in 0..=u8::MAX {
                let selected = usize::from(mask >> 4 & 3);
                let after = match entry {
                    4 => 4,
                    _ if operation == Rep => entry & !selected,
                    _ => entry | selected,
                };
                let status = Instruction::new(operation, ImmediateByte, O::Byte(mask));
                for (opcode, name, width_bit) in [
                    (0x09, Ora, 2),
                    (0x29, And, 2),
                    (0x49, Eor, 2),
                    (0x69, Adc, 2),
                    (0x89, Bit, 2),
                    (0xa9, Lda, 2),
                    (0xc9, Cmp, 2),
                    (0xe9, Sbc, 2),
                    (0xa0, Ldy, 1),
                    (0xa2, Ldx, 1),
                    (0xc0, Cpy, 1),
                    (0xe0, Cpx, 1),
                ] {
                    let narrow = after == 4 || after & width_bit != 0;
                    let (operand, wrong, raw) = if narrow {
                        (O::Byte(0x37), O::Word(0x9537), vec![opcode, 0x37])
                    } else {
                        (O::Word(0x9537), O::Byte(0x37), vec![opcode, 0x37, 0x95])
                    };
                    let op = Instruction::new(name, Immediate, operand);
                    let nop = Instruction::new(Nop, Implied, O::None);
                    let input = [&[code, mask][..], &raw, &[0xea]].concat();
                    let mode = MODES[after];

                    let mut assembly = Assembler::new();
                    assembly
                        .emit(status.clone())
                        .emit(op.clone())
                        .emit(nop.clone());
                    let result = assembly.assemble(AT, initial).unwrap();
                    assert_eq!(result.bytes(), input);
                    assert_eq!(result.instruction_modes(), [initial, mode, mode]);
                    let dis = disassemble_linear(&input, AT, initial).unwrap();
                    assert_eq!(dis.instructions.len(), 3);
                    for (item, (offset, before, instruction)) in dis.instructions.iter().zip([
                        (0, initial, &status),
                        (2, mode, &op),
                        (2 + raw.len(), mode, &nop),
                    ]) {
                        assert_eq!(item.offset, offset);
                        assert_eq!(item.mode_before, before);
                        assert_eq!(item.mode_after, Some(mode));
                        assert_eq!(&item.decoded.instruction, instruction);
                    }
                    assert_eq!(dis.instructions[1].raw, raw);
                    let mut bad = Assembler::new();
                    bad.emit(status.clone())
                        .emit(Instruction::new(name, Immediate, wrong));
                    assert!(matches!(
                        bad.assemble(AT, initial),
                        Err(AssemblerError::Encode(_))
                    ));
                    assert!(matches!(
                        disassemble_linear(&input[..raw.len() + 1], AT, initial),
                        Err(DisassemblyError::Decode { offset: 2, .. })
                    ));
                }
            }
        }
    }
}
