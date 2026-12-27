//! WDC W65C816S Table 5-5 and sections 7.8.3 and 7.10. Project the last writer of each
//! status bit over two instructions. E forces both widths to eight bits.
use super::*;

fn mode() -> CpuMode {
    match kani::any::<u8>() {
        0 => CpuMode::Emulation,
        1 => CpuMode::NATIVE_M8_X8,
        2 => CpuMode::NATIVE_M8_X16,
        3 => CpuMode::NATIVE_M16_X8,
        _ => CpuMode::NATIVE_M16_X16,
    }
}

fn status(set: bool, bits: u8) -> Instruction {
    Instruction::new(
        if set { Mnemonic::Sep } else { Mnemonic::Rep },
        AddressingMode::ImmediateByte,
        Operand::Byte(bits),
    )
}

#[kani::proof]
fn last_writer() {
    let initial = mode();
    let (a, b): (u8, u8) = (kani::any(), kani::any());
    let (first, last): (bool, bool) = (kani::any(), kani::any());
    let mid = transition_mode(initial, &status(first, a)).unwrap();
    let end = transition_mode(mid, &status(last, b)).unwrap();
    let narrow = |mask: u8, old: Width| {
        initial == CpuMode::Emulation
            || if b & mask != 0 {
                last
            } else if a & mask != 0 {
                first
            } else {
                old == Width::Eight
            }
    };
    let m = narrow(0x20, initial.widths().accumulator);
    let x = narrow(0x10, initial.widths().index);
    assert_eq!(end == CpuMode::Emulation, initial == CpuMode::Emulation);
    assert_eq!(end.widths().accumulator == Width::Eight, m);
    assert_eq!(end.widths().index == Width::Eight, x);
    let immediate =
        |op| crate::InstructionForm::new(op, AddressingMode::Immediate).operand_len(end.widths());
    assert_eq!(immediate(Mnemonic::Lda), if m { 1 } else { 2 });
    assert_eq!(immediate(Mnemonic::Ldx), if x { 1 } else { 2 });
}

#[kani::proof]
fn unknown_mode() {
    let initial = mode();
    let next = |op| {
        transition_mode(
            initial,
            &Instruction::new(op, AddressingMode::Implied, Operand::None),
        )
    };
    assert_eq!(next(Mnemonic::Xce), None);
    assert_eq!(
        next(Mnemonic::Plp),
        (initial == CpuMode::Emulation).then_some(initial)
    );
    assert_eq!(next(Mnemonic::Nop), Some(initial));
}
