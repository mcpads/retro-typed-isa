//! ARM DDI 0100I A4.1.12, 19, 32–33, 36–39, 96 and A5.5.
//! Check the instruction fields without assuming a coprocessor is present.
use super::*;
use arm7tdmi::{
    Coprocessor as Cp, CoprocessorOpcode as Cop, CoprocessorRegister as Cr, IndexMode,
    RotatedImmediate, StatusMask, StatusRegister, StatusSource,
};

fn unconditional(word: u32, typed: A5) {
    check::<Arm946EsArm>(PC, &(word | 0xf000_0000).to_le_bytes(), typed);
}

#[test]
fn cdp_mcr_mrc_selectors() {
    // Bit 4 separates CDP from MCR/MRC. Bit 20 is the low opcode bit
    // for CDP and selects the direction for MCR/MRC.
    for cp in 0..16u32 {
        let coprocessor = Cp::new(cp as u8).unwrap();
        for n in 0..16u32 {
            let first = Cr::new(n as u8).unwrap();
            let second = Cr::new(15 - n as u8).unwrap();
            for op in 0..16u32 {
                for sub in 0..8u32 {
                    let info = sub as u8;
                    let word = 0x0e00_9000 | op << 20 | n << 16 | cp << 8 | sub << 5 | (15 - n);
                    let destination = Cr::new(9).unwrap();
                    let opcode = Cop::new(op as u8).unwrap();
                    arm(
                        0x1000_0000 | word,
                        A::CoprocessorDataOperation {
                            condition: C::NotEqual,
                            coprocessor,
                            opcode,
                            info,
                            destination,
                            first,
                            second,
                        },
                    );
                    unconditional(
                        word,
                        A5::CoprocessorDataOperation2 {
                            coprocessor,
                            opcode,
                            info,
                            destination,
                            first,
                            second,
                        },
                    );
                    let opcode = (op / 2) as u8;
                    let load = op % 2 != 0;
                    let arm_register = reg(9);
                    arm(
                        0x1000_0010 | word,
                        A::CoprocessorRegisterTransfer {
                            condition: C::NotEqual,
                            load,
                            coprocessor,
                            opcode,
                            info,
                            arm_register,
                            first,
                            second,
                        },
                    );
                    unconditional(
                        word | 16,
                        A5::CoprocessorRegisterTransfer2 {
                            load,
                            coprocessor,
                            opcode,
                            info,
                            arm_register,
                            first,
                            second,
                        },
                    );
                }
            }
        }
    }
}

#[test]
fn armv5te_double_transfers() {
    // MCRR/MRRC carry Rd first in bits 15:12 and Rn second in bits 19:16.
    // Use distinct non-PC registers. The 1111 versions require ARMv6.
    for d in 0..15u32 {
        for n in 0..15u32 {
            if d == n {
                continue;
            }
            for op in 0..16u32 {
                for load in [false, true] {
                    let word = 0xec40_050b | (u32::from(load) << 20) | n << 16 | d << 12 | op << 4;
                    let typed = A5::CoprocessorDoubleRegisterTransfer {
                        condition: C::Always,
                        load,
                        coprocessor: Cp::new(5).unwrap(),
                        opcode: Cop::new(op as u8).unwrap(),
                        first_arm_register: reg(d as u16),
                        second_arm_register: reg(n as u16),
                        coprocessor_register: Cr::new(11).unwrap(),
                    };
                    check::<Arm946EsArm>(PC, &word.to_le_bytes(), typed);
                }
            }
        }
    }
}

#[test]
fn ldc_stc_modes() {
    use IndexMode::*;
    let register = Cr::new(13).unwrap();
    let base = reg(2);
    let coprocessor = Cp::new(5).unwrap();
    // P:U:W, leaving the transfer-length bit and load bit separate.
    for (pu_w, add, index) in [
        (0x0100_0000, false, Offset),
        (0x0180_0000, true, Offset),
        (0x0120_0000, false, PreIndexed),
        (0x01a0_0000, true, PreIndexed),
        (0x0020_0000, false, PostIndexed),
        (0x00a0_0000, true, PostIndexed),
        (0x0080_0000, true, CoprocessorUnindexed),
    ] {
        for long in [false, true] {
            for load in [false, true] {
                for offset_words in 0..=u8::MAX {
                    let word = 0x0c02_d500
                        | pu_w
                        | (u32::from(long) << 22)
                        | (u32::from(load) << 20)
                        | u32::from(offset_words);
                    arm(
                        0x1000_0000 | word,
                        A::CoprocessorDataTransfer {
                            condition: C::NotEqual,
                            load,
                            long,
                            coprocessor,
                            register,
                            base,
                            offset_words,
                            add,
                            index,
                        },
                    );
                    unconditional(
                        word,
                        A5::CoprocessorDataTransfer2 {
                            load,
                            long,
                            coprocessor,
                            register,
                            base,
                            offset_words,
                            add,
                            index,
                        },
                    );
                }
            }
        }
    }
}

#[test]
fn psr_direction_and_field_mask() {
    for (cond, condition) in CONDITIONS.into_iter().enumerate() {
        for (bit, destination) in [
            (0, StatusRegister::Current),
            (1 << 22, StatusRegister::Saved),
        ] {
            let hi = (cond as u32) << 28 | bit;
            for r in 0..15u32 {
                arm(
                    hi | 0x010f_0000 | r << 12,
                    A::MoveStatusToRegister {
                        condition,
                        source: destination,
                        destination: reg(r as u16),
                    },
                );
            }
            for field in 1..16u32 {
                let mask = StatusMask::new(field as u8).unwrap();
                let fixed = hi | 0x0120_f000 | field << 16;
                for r in 0..15u32 {
                    arm(
                        fixed | r,
                        A::MoveToStatusRegister {
                            condition,
                            destination,
                            mask,
                            source: StatusSource::Register(reg(r as u16)),
                        },
                    );
                }
                for rot in 0..16u32 {
                    let value = RotatedImmediate::new(0xad, (2 * rot) as u8).unwrap();
                    arm(
                        fixed | 0x0200_00ad | rot << 8,
                        A::MoveToStatusRegister {
                            condition,
                            destination,
                            mask,
                            source: StatusSource::Immediate(value),
                        },
                    );
                }
            }
        }
    }
}
