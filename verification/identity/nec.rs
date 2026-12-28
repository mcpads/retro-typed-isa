//! NEC V Series User's Manual, chapter 2 (word formats), and the V30MZ
//! hardware manual's instruction tables. Native 0F extensions are V30-only.
use super::check;
use v30::{
    BitFieldLength, BitIndex, CodeLocation, Condition, EffectiveAddress,
    EffectiveAddressBase as Base, EffectiveAddressDisplacement::Signed, Instruction as I, Operand,
    OperandSize, Register8 as B, Register16 as W, ShiftCount, V30,
};
use v30mz::V30Mz;

const PC: CodeLocation = CodeLocation {
    seg: 0,
    off: 0x1000,
};
const BYTE: [B; 8] = [B::AL, B::CL, B::DL, B::BL, B::AH, B::CH, B::DH, B::BH];
const WORD: [W; 8] = [W::AX, W::CX, W::DX, W::BX, W::SP, W::BP, W::SI, W::DI];

fn register(w: u8, n: u8) -> Operand {
    if w == 0 {
        Operand::Reg8(BYTE[n as usize])
    } else {
        Operand::Reg16(WORD[n as usize])
    }
}

#[test]
fn v30_modrm_direction_width_and_groups() {
    shared_selectors(|bytes, insn| check::<V30>(PC, bytes, insn));
}

#[test]
fn v30mz_modrm_direction_width_and_groups() {
    shared_selectors(|bytes, insn| {
        check::<V30Mz>(PC, bytes, v30mz::Instruction::new(insn).unwrap());
    });
}

fn shared_selectors(pair: impl Fn(&[u8], I)) {
    use Base::*;
    for w in [0, 1] {
        let size = if w == 0 {
            OperandSize::Byte
        } else {
            OperandSize::Word
        };
        for (m, base) in (0..).zip([BxSi, BxDi, BpSi, BpDi, Si, Di, Bp, Bx]) {
            // Mod=01 and a nonzero disp8 avoid shorter accumulator and
            // register aliases. Only the D bit exchanges operand roles.
            let mem =
                || Operand::Mem(EffectiveAddress::new(None, base, Signed(-43), size).unwrap());
            for r in 0..8 {
                let reg = || register(w, r);
                for dir in [0, 2] {
                    let dest = || if dir == 0 { mem() } else { reg() };
                    let src = || if dir == 0 { reg() } else { mem() };
                    for (op, insn) in [
                        (
                            0x00,
                            I::Add {
                                dest: dest(),
                                src: src(),
                            },
                        ),
                        (
                            0x08,
                            I::Or {
                                dest: dest(),
                                src: src(),
                            },
                        ),
                        (
                            0x10,
                            I::Adc {
                                dest: dest(),
                                src: src(),
                            },
                        ),
                        (
                            0x18,
                            I::Sbb {
                                dest: dest(),
                                src: src(),
                            },
                        ),
                        (
                            0x20,
                            I::And {
                                dest: dest(),
                                src: src(),
                            },
                        ),
                        (
                            0x28,
                            I::Sub {
                                dest: dest(),
                                src: src(),
                            },
                        ),
                        (
                            0x30,
                            I::Xor {
                                dest: dest(),
                                src: src(),
                            },
                        ),
                        (
                            0x38,
                            I::Cmp {
                                a: dest(),
                                b: src(),
                            },
                        ),
                        (
                            0x88,
                            I::Mov {
                                dest: dest(),
                                src: src(),
                            },
                        ),
                    ] {
                        pair(&[op | dir | w, 0x40 | r << 3 | m, 0xd5], insn);
                    }
                }
            }
            let operand = || register(w, m);
            for (g, insn) in (2..).zip([
                I::Not { dest: operand() },
                I::Neg { dest: operand() },
                I::Mul { src: operand() },
                I::Imul { src: operand() },
                I::Div { src: operand() },
                I::Idiv { src: operand() },
            ]) {
                pair(&[0xf6 | w, 0xc0 | g << 3 | m], insn);
            }
            for (op, count) in [
                (0xd0, ShiftCount::One),
                (0xd2, ShiftCount::Cl),
                (0xc0, ShiftCount::Imm8(5)),
            ] {
                for (g, insn) in [
                    (
                        0,
                        I::Rol {
                            dest: operand(),
                            count,
                        },
                    ),
                    (
                        1,
                        I::Ror {
                            dest: operand(),
                            count,
                        },
                    ),
                    (
                        2,
                        I::Rcl {
                            dest: operand(),
                            count,
                        },
                    ),
                    (
                        3,
                        I::Rcr {
                            dest: operand(),
                            count,
                        },
                    ),
                    (
                        4,
                        I::Shl {
                            dest: operand(),
                            count,
                        },
                    ),
                    (
                        5,
                        I::Shr {
                            dest: operand(),
                            count,
                        },
                    ),
                    (
                        7,
                        I::Sar {
                            dest: operand(),
                            count,
                        },
                    ),
                ] {
                    let bytes = [op | w, 0xc0 | g << 3 | m, 5];
                    pair(&bytes[..if op == 0xc0 { 3 } else { 2 }], insn);
                }
            }
        }
    }
    use Condition::*;
    for (code, cond) in (0x70..).zip([O, No, B, Nb, E, Ne, Be, A, S, Ns, P, Np, L, Ge, Le, G]) {
        pair(&[code, 0xc1], I::Jcc { cond, target: -63 });
    }
}

#[test]
fn native_nibble_bit_and_bitfield_operations() {
    for (code, insn) in [(0x20, I::Add4s), (0x22, I::Sub4s), (0x26, I::Cmp4s)] {
        check::<V30>(PC, &[0x0f, code], insn);
    }
    for (n, bit_offset) in (0..).zip(BYTE) {
        let rm = Operand::Reg8(bit_offset);
        check::<V30>(PC, &[0x0f, 0x28, 0xc0 | n], I::Rol4 { rm: rm.clone() });
        check::<V30>(PC, &[0x0f, 0x2a, 0xc0 | n], I::Ror4 { rm });
        for (m, length) in (0..).zip(BYTE) {
            let modrm = 0xc0 | m << 3 | n;
            check::<V30>(PC, &[0x0f, 0x31, modrm], I::Ins { bit_offset, length });
            check::<V30>(PC, &[0x0f, 0x33, modrm], I::Ext { bit_offset, length });
        }
        for l in 0..16 {
            let length = BitFieldLength::try_from(l).unwrap();
            check::<V30>(
                PC,
                &[0x0f, 0x39, 0xc0 | n, l],
                I::InsImm { bit_offset, length },
            );
            check::<V30>(
                PC,
                &[0x0f, 0x3b, 0xc0 | n, l],
                I::ExtImm { bit_offset, length },
            );
        }
        for w in [0, 1] {
            for (base, bit) in [(0x10, BitIndex::Cl), (0x18, BitIndex::Immediate(6))] {
                for (op, insn) in [
                    (
                        0,
                        I::Test1 {
                            target: register(w, n),
                            bit,
                        },
                    ),
                    (
                        2,
                        I::Clr1 {
                            target: register(w, n),
                            bit,
                        },
                    ),
                    (
                        4,
                        I::Set1 {
                            target: register(w, n),
                            bit,
                        },
                    ),
                    (
                        6,
                        I::Not1 {
                            target: register(w, n),
                            bit,
                        },
                    ),
                ] {
                    let bytes = [0x0f, base | op | w, 0xc0 | n, 6];
                    check::<V30>(PC, &bytes[..if base == 0x18 { 4 } else { 3 }], insn);
                }
            }
        }
    }
}
