//! NEC V Series User’s Manual, chapter 2 and ModR/M tables, and V30MZ
//! Hardware manual pp. 15–16. Distinguish width from serialized length.
use super::{check, reject};
use v30::{
    CallTarget, CodeLocation, EffectiveAddress as Ea, EffectiveAddressBase as Base,
    EffectiveAddressDisplacement::Absolute,
    FloatingPointOperand, Instruction as I, JmpTarget,
    Operand::*,
    OperandSize::{self, Byte, Word},
    Register8 as B, Register16 as W, SegmentRegister as S, V30,
};
use v30mz::V30Mz;

const PC: CodeLocation = CodeLocation {
    seg: 0,
    off: 0x1000,
};

fn pair(bytes: &[u8], i: I) {
    let mz = v30mz::Instruction::new(i.clone()).unwrap();
    check::<V30>(PC, bytes, i);
    check::<V30Mz>(PC, bytes, mz);
}

fn mem(size: OperandSize) -> Ea {
    Ea::new(None, Base::Direct, Absolute(0x8321), size).unwrap()
}

fn accepted(i: &I) -> [bool; 3] {
    [
        v30::encode_bytes(i).is_ok(),
        v30::InstructionForm::of(i).is_some(),
        v30mz::Instruction::new(i.clone()).is_ok(),
    ]
}

#[test]
fn operand_classes_and_widths() {
    // R=general register, M=memory, I=immediate, S=segment register,
    // C=code segment, X=an operand confined to control transfers.
    let operands = [
        ('R', 8, Reg8(B::AL)),
        ('R', 8, Reg8(B::DH)),
        ('R', 16, Reg16(W::AX)),
        ('R', 16, Reg16(W::BX)),
        ('M', 8, Mem(mem(Byte))),
        ('M', 16, Mem(mem(Word))),
        ('I', 8, Imm8(0x80)),
        ('I', 16, Imm16(0xff80)),
        ('S', 16, Sreg(S::DS)),
        ('C', 16, Sreg(S::CS)),
        ('X', 8, Rel8(5)),
        ('X', 16, Rel16(5)),
        ('X', 32, Far { seg: 3, off: 4 }),
    ];
    let mut wrong = Vec::new();
    for (left, n, a) in &operands {
        for (right, m, b) in &operands {
            let classes = (*left, *right);
            let rr = matches!(classes, ('R', 'R' | 'M') | ('M', 'R'));
            let imm = matches!(classes, ('R' | 'M', 'I'));
            let seg = matches!(classes, ('S', 'R' | 'M') | ('R' | 'M', 'C' | 'S'));
            let alu = rr || imm;
            for (i, allowed) in [
                (
                    I::Mov {
                        dest: a.clone(),
                        src: b.clone(),
                    },
                    alu || seg,
                ),
                (
                    I::Add {
                        dest: a.clone(),
                        src: b.clone(),
                    },
                    alu,
                ),
                (
                    I::Adc {
                        dest: a.clone(),
                        src: b.clone(),
                    },
                    alu,
                ),
                (
                    I::Sub {
                        dest: a.clone(),
                        src: b.clone(),
                    },
                    alu,
                ),
                (
                    I::Sbb {
                        dest: a.clone(),
                        src: b.clone(),
                    },
                    alu,
                ),
                (
                    I::And {
                        dest: a.clone(),
                        src: b.clone(),
                    },
                    alu,
                ),
                (
                    I::Or {
                        dest: a.clone(),
                        src: b.clone(),
                    },
                    alu,
                ),
                (
                    I::Xor {
                        dest: a.clone(),
                        src: b.clone(),
                    },
                    alu,
                ),
                (
                    I::Cmp {
                        a: a.clone(),
                        b: b.clone(),
                    },
                    alu,
                ),
                (
                    I::Test {
                        a: a.clone(),
                        b: b.clone(),
                    },
                    alu,
                ),
                (
                    I::Xchg {
                        a: a.clone(),
                        b: b.clone(),
                    },
                    rr,
                ),
            ] {
                let expected = allowed && n == m;
                let seen = accepted(&i);
                if seen != [expected; 3] {
                    wrong.push((i, expected, seen));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} mismatches, first {:?}",
        wrong.len(),
        wrong.first()
    );
}

#[test]
fn fixed_width_memory_forms() {
    // A segment:offset pair uses two words. LEA and external commands
    // use the profile's word EA tag, not a claim about device data size.
    let mut wrong = Vec::new();
    for size in [Byte, Word] {
        let m = mem(size);
        let ok = size == Word;
        for i in [
            I::Push { src: Mem(m) },
            I::Pop { dest: Mem(m) },
            I::Call {
                target: CallTarget::IndirectNear(Mem(m)),
            },
            I::Jmp {
                target: JmpTarget::IndirectNear(Mem(m)),
            },
            I::Call {
                target: CallTarget::IndirectFar(m),
            },
            I::Jmp {
                target: JmpTarget::IndirectFar(m),
            },
            I::Lds {
                dest: W::BX,
                src: m,
            },
            I::Les {
                dest: W::BX,
                src: m,
            },
            I::Lea {
                dest: W::BX,
                src: m,
            },
            I::Bound {
                index: W::BX,
                bounds: m,
            },
            I::Esc {
                operation: 3.try_into().unwrap(),
                operand: FloatingPointOperand::Memory(m),
            },
        ] {
            if accepted(&i) != [ok; 3] {
                wrong.push(i);
            }
        }
        let fpo2 = I::Fpo2 {
            operation: 3.try_into().unwrap(),
            operand: FloatingPointOperand::Memory(m),
        };
        if accepted(&fpo2) != [ok, ok, false] {
            wrong.push(fpo2);
        }
    }
    assert!(
        wrong.is_empty(),
        "{} mismatches, first {:?}",
        wrong.len(),
        wrong.first()
    );
}

#[test]
fn modrm_displacement_boundaries() {
    super::nec_address::addresses(false);
}

// V30MZ counts repeated overrides. The final one determines the segment,
// while the source spelling still contains every preceding prefix.
#[test]
fn segment_runs_through_first_overlong_prefix() {
    use super::nec_address::SEGMENTS;
    for len in 1..=8 {
        for digits in 0..(1u32 << (2 * len)) {
            let mut raw = Vec::new();
            let mut prefixes = Vec::new();
            for pos in 0..len {
                let (byte, s) = SEGMENTS[((digits >> (2 * pos)) & 3) as usize];
                raw.push(byte);
                prefixes.push(v30mz::Prefix::Segment(s));
            }
            let (byte, s) = SEGMENTS[((digits >> (2 * (len - 1))) & 3) as usize];
            raw.extend([0x03, 0x06, 0x21, 0x83]);
            if len == 8 {
                reject::<V30Mz>(PC, &raw);
                continue;
            }
            let i = I::Add {
                dest: Reg16(W::AX),
                src: Mem(mem(Word).with_segment(Some(s))),
            };
            let d = v30mz::decode_bytes(&raw).unwrap();
            assert_eq!(d.source_bytes(), raw);
            assert_eq!(d.prefixes().as_slice(), prefixes);
            assert_eq!(d.instruction().as_v_series(), &i);
            pair(&[byte, 0x03, 0x06, 0x21, 0x83], i);
        }
    }
}
