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
pub(crate) fn v30mz_modrm_direction_width_and_groups() {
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
pub(crate) fn native_nibble_bit_and_bitfield_operations() {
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

// V Series native-mode instruction formats and V30MZ A13761EJ1V0UM00,
// Appendix A. Use the Intel spellings of the public V30 API. For far
// transfers, the offset comes before the segment in the byte stream.
#[test]
fn shared_flags_strings_io_and_control() {
    use v30::{CallTarget, JmpTarget, LoopCondition, PortAddress::*};

    let pair = |bytes: &[u8], op: I| {
        check::<V30>(PC, bytes, op.clone());
        check::<V30Mz>(PC, bytes, v30mz::Instruction::new(op).unwrap());
    };
    for (byte, op) in [
        (0x27, I::Daa),
        (0x2f, I::Das),
        (0x37, I::Aaa),
        (0x3f, I::Aas),
        (0x60, I::Pusha),
        (0x61, I::Popa),
        (0x6c, I::Insb),
        (0x6d, I::Insw),
        (0x6e, I::Outsb),
        (0x6f, I::Outsw),
        (0x90, I::Nop),
        (0x98, I::Cbw),
        (0x99, I::Cwd),
        (0x9b, I::Wait),
        (0x9c, I::Pushf),
        (0x9d, I::Popf),
        (0x9e, I::Sahf),
        (0x9f, I::Lahf),
        (0xa4, I::Movsb),
        (0xa5, I::Movsw),
        (0xa6, I::Cmpsb),
        (0xa7, I::Cmpsw),
        (0xaa, I::Stosb),
        (0xab, I::Stosw),
        (0xac, I::Lodsb),
        (0xad, I::Lodsw),
        (0xae, I::Scasb),
        (0xaf, I::Scasw),
        (0xc3, I::Ret { pop: 0 }),
        (0xc9, I::Leave),
        (0xcb, I::Retf { pop: 0 }),
        (0xcc, I::Int { vector: 3 }),
        (0xce, I::Into),
        (0xcf, I::Iret),
        (0xd7, I::Xlat),
        (0xec, I::InAl { port: Dx }),
        (0xed, I::InAx { port: Dx }),
        (0xee, I::OutAl { port: Dx }),
        (0xef, I::OutAx { port: Dx }),
        (0xf4, I::Hlt),
        (0xf5, I::Cmc),
        (0xf8, I::Clc),
        (0xf9, I::Stc),
        (0xfa, I::Cli),
        (0xfb, I::Sti),
        (0xfc, I::Cld),
        (0xfd, I::Std),
    ] {
        pair(&[byte], op);
    }
    for byte in 0..=u8::MAX {
        let port = Imm8(byte);
        let target = byte as i8;
        for (code, op) in [
            (
                0xe0,
                I::Loop {
                    condition: LoopCondition::NotEqual,
                    target,
                },
            ),
            (
                0xe1,
                I::Loop {
                    condition: LoopCondition::Equal,
                    target,
                },
            ),
            (
                0xe2,
                I::Loop {
                    condition: LoopCondition::Always,
                    target,
                },
            ),
            (
                0xe3,
                I::Jcc {
                    cond: Condition::Cxz,
                    target,
                },
            ),
            (0xe4, I::InAl { port }),
            (0xe5, I::InAx { port }),
            (0xe6, I::OutAl { port }),
            (0xe7, I::OutAx { port }),
            (
                0xeb,
                I::Jmp {
                    target: JmpTarget::Rel8(target),
                },
            ),
        ] {
            pair(&[code, byte], op);
        }
        if byte != 3 {
            pair(&[0xcd, byte], I::Int { vector: byte });
        }
        pair(
            &[0xc8, 0xca, 0x91, byte],
            I::Enter {
                frame_size: 0x91ca,
                nesting_level: byte,
            },
        );
    }
    for (op, insn) in [
        (
            0x9a,
            I::Call {
                target: CallTarget::Far {
                    seg: 0x86ae,
                    off: 0x250c,
                },
            },
        ),
        (
            0xea,
            I::Jmp {
                target: JmpTarget::Far {
                    seg: 0x86ae,
                    off: 0x250c,
                },
            },
        ),
    ] {
        pair(&[op, 0x0c, 0x25, 0xae, 0x86], insn);
    }
    for (op, insn) in [
        (
            0xe8,
            I::Call {
                target: CallTarget::Rel16(-0x347),
            },
        ),
        (
            0xe9,
            I::Jmp {
                target: JmpTarget::Rel16(-0x347),
            },
        ),
        (0xc2, I::Ret { pop: 0xfcb9 }),
        (0xca, I::Retf { pop: 0xfcb9 }),
    ] {
        pair(&[op, 0xb9, 0xfc], insn);
    }
    pair(&[0xd4, 10], I::Aam { base: 10 });
    pair(&[0xd5, 10], I::Aad { base: 10 });
}
