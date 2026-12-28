//! NEC U10082EJ1V0UM00, Formats I–VII, system register table and Appendix C.
//! https://files.virtual-boy.com/download/978644/u10082ej1v0um00.pdf#page=145
use super::check;
use v810::{Instruction as I, Register, V810};

fn pair(first: u16, second: u16, expected: I) {
    let [a, b] = first.to_le_bytes();
    let [c, d] = second.to_le_bytes();
    check::<V810>(0x1000, &[a, b, c, d], expected);
}

fn short(first: u16, expected: I) {
    check::<V810>(0x1000, &first.to_le_bytes(), expected);
}

#[test]
fn arithmetic_and_transfers() {
    use v810::{
        FloatingOperation as F, LogicalImmediateOperation as L, MemoryOperation as M,
        RegisterOperation as R,
    };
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
            for (sub, operation) in [
                (0, F::Compare),
                (2, F::ConvertWordToFloat),
                (3, F::ConvertFloatToWord),
                (4, F::Add),
                (5, F::Subtract),
                (6, F::Multiply),
                (7, F::Divide),
                (11, F::TruncateFloatToWord),
            ] {
                pair(
                    0xf800 | fields,
                    sub << 10,
                    I::Floating {
                        operation,
                        source,
                        destination,
                    },
                );
            }
            let immediate = 0x9346u16;
            for (op, operation) in [
                (0x2c, L::Or),
                (0x2d, L::And),
                (0x2e, L::Xor),
                (0x2f, L::MoveHigh),
            ] {
                pair(
                    op << 10 | fields,
                    immediate,
                    I::LogicalImmediate {
                        operation,
                        source,
                        destination,
                        immediate,
                    },
                );
            }
            pair(
                0xa000 | fields,
                immediate,
                I::MoveAddress {
                    source,
                    destination,
                    immediate: immediate as i16,
                },
            );
            pair(
                0xa400 | fields,
                immediate,
                I::AddImmediate {
                    source,
                    destination,
                    immediate: immediate as i16,
                },
            );
            for (op, operation) in [
                (0x30, M::LoadByte),
                (0x31, M::LoadHalfword),
                (0x33, M::LoadWord),
                (0x34, M::StoreByte),
                (0x35, M::StoreHalfword),
                (0x37, M::StoreWord),
                (0x38, M::InputByte),
                (0x39, M::InputHalfword),
                (0x3a, M::CompareExchange),
                (0x3b, M::InputWord),
                (0x3c, M::OutputByte),
                (0x3d, M::OutputHalfword),
                (0x3f, M::OutputWord),
            ] {
                pair(
                    op << 10 | fields,
                    immediate,
                    I::Memory {
                        operation,
                        base: source,
                        register: destination,
                        displacement: immediate as i16,
                    },
                );
            }
        }
    }
}

#[test]
fn bit_strings_and_system_registers() {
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

#[test]
fn immediates_and_control() {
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
    for page in -512i32..512 {
        for low in [0, 2, 0x93ca, 0xfffe] {
            let disp = page * 65536 + i32::from(low);
            let field = page as u16 & 1023;
            pair(0xa800 | field, low, I::JumpRelative(disp));
            pair(0xac00 | field, low, I::JumpAndLink(disp));
        }
    }
}
