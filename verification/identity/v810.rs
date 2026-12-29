//! NEC U10082EJ1V0UM00, Formats I–VII, system register table and Appendix C.
//! https://files.virtual-boy.com/download/978644/u10082ej1v0um00.pdf#page=145
use super::check;
use v810::{Instruction as I, Register, V810};

#[path = "../v810_words.rs"]
mod long;

#[test]
pub(crate) fn first_halfword_partition() {
    let mut assigned = [false; 65536];
    let mut short = |first: u16, i: I| {
        assert!(!assigned[first as usize], "duplicate {first:04x}");
        assigned[first as usize] = true;
        check::<V810>(0x1000, &first.to_le_bytes(), i);
    };
    arithmetic(&mut short);
    bit_strings_and_system_registers(&mut short);
    immediates_and_control(&mut short);
    assert_eq!(assigned.iter().filter(|&&yes| yes).count(), 27246);
    for (first, admitted) in (0..=u16::MAX).zip(assigned) {
        if !admitted {
            use typed_isa_core::TypedIsa;
            // The complement includes prefixes requiring another halfword.
            assert!(
                V810::decode_one(&first.to_le_bytes(), &0x1000).is_err(),
                "{first:04x}"
            );
        }
    }
}

#[test]
fn long_operand_fields() {
    for first in 0xa000..=u16::MAX {
        // First halfword contains all GPR pairs or all high disp26 fields.
        for second in [0, 1, 2, 0x9346, 0x93ca, 0xfffe, 0xffff] {
            long::verify(first, second);
        }
    }
    for first in 0xf800..=0xfbff {
        for sub in 0..64 {
            long::verify(first, sub << 10);
        }
    }
}

fn arithmetic(mut short: impl FnMut(u16, I)) {
    use v810::RegisterOperation as R;
    for x in 0..32u16 {
        for y in 0..32u16 {
            let source = Register::new(x as u8).unwrap();
            let destination = Register::new(y as u8).unwrap();
            let fields = y << 5 | x;
            for (op, operation) in [
                (0, R::Move),
                (1, R::Add),
                (2, R::Subtract),
                (3, R::Compare),
                (4, R::ShiftLeft),
                (5, R::ShiftRight),
                (7, R::ShiftRightArithmetic),
                (8, R::Multiply),
                (9, R::Divide),
                (10, R::MultiplyUnsigned),
                (11, R::DivideUnsigned),
                (12, R::Or),
                (13, R::And),
                (14, R::Xor),
                (15, R::Not),
            ] {
                short(
                    op << 10 | fields,
                    I::Register {
                        operation,
                        source,
                        destination,
                    },
                );
            }
        }
    }
}

fn bit_strings_and_system_registers(mut short: impl FnMut(u16, I)) {
    use v810::{BitStringOperation as B, SystemRegister as S};
    for (sub, op) in [
        (0, B::SearchZeroUp),
        (1, B::SearchZeroDown),
        (2, B::SearchOneUp),
        (3, B::SearchOneDown),
        (8, B::Or),
        (9, B::And),
        (10, B::Xor),
        (11, B::Move),
        (12, B::OrNot),
        (13, B::AndNot),
        (14, B::XorNot),
        (15, B::Not),
    ] {
        short(0x7c00 | sub, I::BitString(op));
    }
    for i in 0..32u16 {
        let r = Register::new(i as u8).unwrap();
        short(0x1800 | i, I::JumpRegister(r));
        for (id, sr) in [
            (0, S::Eipc),
            (1, S::Eipsw),
            (2, S::Fepc),
            (3, S::Fepsw),
            (4, S::Ecr),
            (5, S::Psw),
            (6, S::Pir),
            (7, S::Tkcw),
            (24, S::Chcw),
            (25, S::Adtre),
        ] {
            short(
                0x7400 | i << 5 | id,
                I::StoreSystemRegister {
                    source: sr,
                    destination: r,
                },
            );
            if !matches!(id, 4 | 6 | 7) {
                short(
                    0x7000 | i << 5 | id,
                    I::LoadSystemRegister {
                        source: r,
                        destination: sr,
                    },
                );
            }
        }
    }
}

fn immediates_and_control(mut short: impl FnMut(u16, I)) {
    use v810::{Condition as C, ImmediateOperation as A, ShiftOperation as S};
    let cc = [
        C::Overflow,
        C::CarryOrLower,
        C::ZeroOrEqual,
        C::NotHigher,
        C::Negative,
        C::Always,
        C::LessThan,
        C::LessOrEqual,
        C::NoOverflow,
        C::NoCarryOrNotLower,
        C::NotZeroOrNotEqual,
        C::Higher,
        C::Positive,
        C::Never,
        C::GreaterOrEqual,
        C::GreaterThan,
    ];
    short(0x6400, I::ReturnFromInterrupt);
    short(0x6800, I::Halt);
    for raw in 0..32u16 {
        short(0x6000 | raw, I::Trap(raw as u8));
        for i in 0..32u16 {
            let destination = Register::new(i as u8).unwrap();
            let fields = i << 5 | raw;
            for (op, operation) in [(16, A::Move), (17, A::Add), (19, A::Compare)] {
                let immediate = if raw < 16 { raw as i8 } else { raw as i8 - 32 };
                short(
                    op << 10 | fields,
                    I::Immediate {
                        operation,
                        immediate,
                        destination,
                    },
                );
            }
            for (op, operation) in [(20, S::Left), (21, S::Right), (23, S::RightArithmetic)] {
                short(
                    op << 10 | fields,
                    I::ShiftImmediate {
                        operation,
                        amount: raw as u8,
                        destination,
                    },
                );
            }
            let condition = cc[(raw % 16) as usize];
            let expected = if raw < 16 {
                I::SetFlag {
                    condition,
                    destination,
                }
            } else {
                I::SetFlagWithBit4 {
                    condition,
                    destination,
                }
            };
            short(0x4800 | fields, expected);
        }
    }
    for (index, condition) in cc.into_iter().enumerate() {
        for halfwords in i8::MIN..=i8::MAX {
            let displacement = 2 * i16::from(halfwords);
            let expected = if condition == C::Never {
                match core::num::NonZeroI8::new(halfwords) {
                    None => I::Nop,
                    Some(halfwords) => I::NopWithDisplacement { halfwords },
                }
            } else {
                I::Branch {
                    condition,
                    displacement,
                }
            };
            short(
                0x8000 | (index as u16) << 9 | (displacement as u16 & 511),
                expected,
            );
        }
    }
}
