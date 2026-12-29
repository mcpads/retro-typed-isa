//! Supplement the three per-crate opcode matrices with separately
//! constructed instructions. Use canonical selectors on the NMOS CPU.
use super::check;

#[test]
fn rp2a03_addressing_directions_and_read_modify_write() {
    use rp2a03::{
        AddressingMode::*,
        Instruction,
        Mnemonic::*,
        Operand::{Byte, None, Relative as RelativeDisplacement, Word},
        Rp2A03,
    };
    let pair = |bytes: &[u8], op, mode, operand| {
        let i = Instruction::new(op, mode, operand).unwrap();
        assert_eq!((i.mnemonic(), i.addressing_mode()), (op, mode));
        check::<Rp2A03>(0x8000, bytes, i);
    };
    // MOS MCS6500 Programming Manual Appendix D, group 01.
    for (row, op) in (0..).zip([Ora, And, Eor, Adc, Sta, Lda, Cmp, Sbc]) {
        let top = row << 5;
        for (low, mode) in [
            (1, ZeroPageIndexedIndirectX),
            (5, ZeroPage),
            (9, Immediate),
            (0x11, ZeroPageIndirectIndexedY),
            (0x15, ZeroPageX),
        ] {
            if op == Sta && mode == Immediate {
                continue;
            }
            pair(&[top | low, 0x9a], op, mode, Byte(0x9a));
        }
        for (low, mode) in [(0xd, Absolute), (0x19, AbsoluteY), (0x1d, AbsoluteX)] {
            pair(&[top | low, 0x9a, 0x42], op, mode, Word(0x429a));
        }
    }
    for (top, op) in [
        (0, Asl),
        (0x20, Rol),
        (0x40, Lsr),
        (0x60, Ror),
        (0xc0, Dec),
        (0xe0, Inc),
    ] {
        if top < 0x80 {
            pair(&[top | 0x0a], op, Accumulator, None);
        }
        pair(&[top | 6, 0x9a], op, ZeroPage, Byte(0x9a));
        pair(&[top | 0x16, 0x9a], op, ZeroPageX, Byte(0x9a));
        pair(&[top | 0x0e, 0x9a, 0x42], op, Absolute, Word(0x429a));
        pair(&[top | 0x1e, 0x9a, 0x42], op, AbsoluteX, Word(0x429a));
    }
    for (code, op, mode) in [
        (0x96, Stx, ZeroPageY),
        (0x94, Sty, ZeroPageX),
        (0xb6, Ldx, ZeroPageY),
        (0xb4, Ldy, ZeroPageX),
    ] {
        pair(&[code, 0x9a], op, mode, Byte(0x9a));
    }
    pair(&[0xbe, 0x9a, 0x42], Ldx, AbsoluteY, Word(0x429a));
    pair(&[0xbc, 0x9a, 0x42], Ldy, AbsoluteX, Word(0x429a));
    for (x, op) in (0..).zip([Bpl, Bmi, Bvc, Bvs, Bcc, Bcs, Bne, Beq]) {
        pair(
            &[0x10 | x << 5, 0xbf],
            op,
            Relative,
            RelativeDisplacement(-65),
        );
    }
}

#[test]
pub(crate) fn huc6280_block_fields_ports_and_bit_numbers() {
    use huc6280::{AddressingMode::*, HuC6280, Instruction, Mnemonic::*, Operand as O};
    let pair = |bytes: &[u8], op, mode, operand| {
        let i = Instruction::new(op, mode, operand).unwrap();
        assert_eq!((i.mnemonic(), i.addressing_mode()), (op, mode));
        check::<HuC6280>(0x8000, bytes, i);
    };
    // Hudson S8-88..100. S8-96 continues TIA from S8-95. The table
    // repeats the name TAI, but the flow increments S and alternates D.
    for (code, op) in [
        (0x73, Tii),
        (0xc3, Tdd),
        (0xd3, Tin),
        (0xe3, Tia),
        (0xf3, Tai),
    ] {
        for length in [0u16, 1, 0xc561, u16::MAX] {
            let [lo, hi] = length.to_le_bytes();
            pair(
                &[code, 0x91, 0x23, 0x58, 0xa7, lo, hi],
                op,
                BlockTransfer,
                O::BlockTransfer {
                    source: 0x2391,
                    destination: 0xa758,
                    length,
                },
            );
        }
    }
    for (code, op) in [(3, St0), (0x13, St1), (0x23, St2), (0x43, Tma), (0x53, Tam)] {
        pair(&[code, 4], op, Immediate, O::Byte(4));
    }
    for (code, mode) in [(0x83, ImmediateZeroPage), (0xa3, ImmediateZeroPageX)] {
        pair(
            &[code, 0x95, 0x36],
            Tst,
            mode,
            O::ImmediateZeroPage {
                immediate: 0x95,
                address: 0x36,
            },
        );
    }
    for (code, mode) in [(0x93, ImmediateAbsolute), (0xb3, ImmediateAbsoluteX)] {
        pair(
            &[code, 0x95, 0x36, 0x41],
            Tst,
            mode,
            O::ImmediateAbsolute {
                immediate: 0x95,
                address: 0x4136,
            },
        );
    }
    for bit in 0..8 {
        for (code, op) in [(7, Rmb { bit }), (0x87, Smb { bit })] {
            pair(&[code | bit << 4, 0x76], op, ZeroPage, O::Byte(0x76));
        }
        for (code, op) in [(0x0f, Bbr { bit }), (0x8f, Bbs { bit })] {
            pair(
                &[code | bit << 4, 0x76, 0xbf],
                op,
                ZeroPageRelative,
                O::ZeroPageRelative {
                    address: 0x76,
                    displacement: -65,
                },
            );
        }
    }
}

#[test]
pub(crate) fn w65c816_block_move_destination_first() {
    // W65C816S Table 5-4 and §7.18. The second byte sets DBR.
    use w65c816::{
        AddressingMode::BlockMove, CodeLocation, Instruction, Mnemonic::*, Operand, W65C816M8X8,
        W65C816M8X16, W65C816M16X8, W65C816M16X16,
    };
    let pc = CodeLocation::new(3, 0x8000);
    for (op, mnemonic) in [(0x44, Mvp), (0x54, Mvn)] {
        for source_bank in 0..=255 {
            for destination_bank in [0, 1, 0x7e, 0x80, 0xff] {
                let insn = Instruction::new(
                    mnemonic,
                    BlockMove,
                    Operand::BlockMove {
                        destination_bank,
                        source_bank,
                    },
                );
                let bytes = [op, destination_bank, source_bank];
                check::<W65C816M8X8>(pc, &bytes, insn.clone());
                check::<W65C816M8X16>(pc, &bytes, insn.clone());
                check::<W65C816M16X8>(pc, &bytes, insn.clone());
                check::<W65C816M16X16>(pc, &bytes, insn);
            }
        }
    }
}
