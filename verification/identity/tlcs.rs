//! Toshiba TLCS-900/H CPU900H-168..171. Lower-case r is selected by the
//! prefix. Upper-case R lives in the second byte, even for LD r,R.
use super::check;
use tlcs900h::{
    ArithmeticOperation as A, BitOperation as B, Condition::*, CurrentRegister,
    DestinationMemoryInstruction as D, DestinationMemoryOperation, Instruction as I,
    MemoryAddress::CurrentIndirect, OperandSize::*, RegisterEncoding::Current,
    RegisterInstruction as R, RegisterOperation, ShiftOperation as S, SourceMemoryInstruction as M,
    SourceMemoryOperation, Tlcs900H,
};

const ALU: [A; 8] = [
    A::Add,
    A::AddCarry,
    A::Subtract,
    A::SubtractCarry,
    A::And,
    A::Xor,
    A::Or,
    A::Compare,
];
const SHIFT: [S; 8] = [
    S::RotateLeftCircular,
    S::RotateRightCircular,
    S::RotateLeftCarry,
    S::RotateRightCarry,
    S::ShiftLeftArithmetic,
    S::ShiftRightArithmetic,
    S::ShiftLeftLogical,
    S::ShiftRightLogical,
];

const CC: [tlcs900h::Condition; 16] = [
    False,
    LessThan,
    LessOrEqual,
    UnsignedLessOrEqual,
    ParityEvenOrOverflow,
    Minus,
    Zero,
    Carry,
    True,
    GreaterOrEqual,
    GreaterThan,
    UnsignedGreaterThan,
    ParityOddOrNoOverflow,
    Plus,
    NotZero,
    NotCarry,
];

fn reg(i: u8) -> CurrentRegister {
    CurrentRegister::new(i).unwrap()
}

#[test]
fn register_and_memory_directions() {
    for (offset, size) in [(0, Byte), (0x10, Word), (0x20, Long)] {
        for i in 0..8 {
            let r = |op, instruction| {
                check::<Tlcs900H>(
                    0,
                    &[0xc8 | offset | i, op],
                    I::Register(RegisterOperation {
                        size,
                        register: Current(reg(i)),
                        instruction,
                    }),
                )
            };
            let m = |op, instruction| {
                check::<Tlcs900H>(
                    0,
                    &[0x80 | offset | i, op],
                    I::SourceMemory(SourceMemoryOperation {
                        size,
                        source: CurrentIndirect(reg(i)),
                        instruction,
                    }),
                )
            };
            for j in 0..8 {
                let other = reg(j);
                r(0x88 | j, R::LoadToCurrent(other));
                r(0x98 | j, R::LoadFromCurrent(other));
                r(0xa8 | j, R::LoadSmallImmediate(j));
                m(0x20 | j, M::LoadToCurrent(other));
                if size != Long {
                    r(0xb8 | j, R::ExchangeCurrent(other));
                    r(0xd8 | j, R::CompareSmallImmediate(j));
                    m(0x30 | j, M::ExchangeCurrent(other));
                }
                check::<Tlcs900H>(
                    0,
                    &[0xb0 | i, 0x40 + offset + j],
                    I::DestinationMemory(DestinationMemoryOperation {
                        destination: CurrentIndirect(reg(i)),
                        instruction: D::LoadFromCurrent {
                            size,
                            source: other,
                        },
                    }),
                );
                for (row, operation) in (8..).zip(ALU) {
                    let op = row << 4 | j;
                    r(op, R::ArithmeticCurrent { operation, other });
                    m(
                        op,
                        M::ArithmeticCurrent {
                            operation,
                            current: other,
                            destination_is_memory: false,
                        },
                    );
                    m(
                        op | 8,
                        M::ArithmeticCurrent {
                            operation,
                            current: other,
                            destination_is_memory: true,
                        },
                    );
                }
            }
            for (code, operation) in (0..).zip(SHIFT) {
                r(0xf8 | code, R::ShiftAccumulator(operation));
                if size != Long {
                    m(0x78 | code, M::Shift(operation));
                }
                for count in 1..=16 {
                    check::<Tlcs900H>(
                        0,
                        &[0xc8 | offset | i, 0xe8 | code, count % 16],
                        I::Register(RegisterOperation {
                            size,
                            register: Current(reg(i)),
                            instruction: R::ShiftImmediate { operation, count },
                        }),
                    );
                }
            }
            if size == Word {
                r(0x0e, R::BitSearchForward);
                r(0x0f, R::BitSearchBackward);
            }
            if size != Byte {
                r(0x12, R::ExtendZero);
                r(0x13, R::ExtendSign);
            }
            if size != Long {
                if matches!(i, 3 | 5) {
                    for (op, insn) in (0x10..).zip([
                        M::LoadIncrement,
                        M::LoadIncrementRepeat,
                        M::LoadDecrement,
                        M::LoadDecrementRepeat,
                    ]) {
                        m(op, insn);
                    }
                }
                for (op, insn) in (0x14..).zip([
                    M::CompareIncrement,
                    M::CompareIncrementRepeat,
                    M::CompareDecrement,
                    M::CompareDecrementRepeat,
                ]) {
                    m(op, insn);
                }
            }
        }
    }
}

#[test]
fn bit_and_condition_selectors() {
    let bits = [
        B::AndCarry,
        B::OrCarry,
        B::XorCarry,
        B::LoadCarry,
        B::StoreCarry,
        B::TestAndSet,
        B::Reset,
        B::Set,
        B::Change,
        B::Test,
    ];
    for i in 0..8 {
        let d = |op, instruction| {
            check::<Tlcs900H>(
                0,
                &[0xb0 | i, op],
                I::DestinationMemory(DestinationMemoryOperation {
                    destination: CurrentIndirect(reg(i)),
                    instruction,
                }),
            )
        };
        for j in 0..8 {
            d(0x20 | j, D::LoadAddressWord(reg(j)));
            d(0x30 | j, D::LoadAddressLong(reg(j)));
            for (code, operation) in (0..).zip(bits) {
                d(
                    0x80 | (code << 3) | j,
                    D::BitImmediate { operation, bit: j },
                );
            }
        }
        for (code, cond) in (0..).zip(CC) {
            d(0xd0 | code, D::Jump(cond));
            d(0xe0 | code, D::Call(cond));
            if i == 0 {
                d(0xf0 | code, D::Return(cond));
            }
        }
    }
}

// Toshiba CPU900H-158, -164, -166 and Appendix C. The note on p. 98
// explicitly allows nonzero LDX filler in positions 2, 4 and 6.
#[test]
fn main_selectors_and_immediate_order() {
    use tlcs900h::MainInstruction::*;
    let main = |bytes: &[u8], op| check::<Tlcs900H>(0, bytes, I::Main(op));
    for (code, op) in [
        (0, Nop),
        (2, PushStatus),
        (3, PopStatus),
        (5, Halt),
        (7, ReturnFromInterrupt),
        (12, IncrementRegisterFilePointer),
        (13, DecrementRegisterFilePointer),
        (14, Return),
        (0x10, ResetCarry),
        (0x11, SetCarry),
        (0x12, ComplementCarry),
        (0x13, ZeroToCarry),
        (0x14, PushAccumulator),
        (0x15, PopAccumulator),
        (0x16, ExchangeFlags),
        (0x18, PushFlags),
        (0x19, PopFlags),
    ] {
        main(&[code], op);
    }
    for i in 0..7 {
        main(&[6, i], EnableInterrupt(i));
    }
    main(&[6, 7], DisableInterrupt);
    main(
        &[8, 0x21, 0x96],
        LoadDirect8Byte {
            address: 0x21,
            value: 0x96,
        },
    );
    main(&[9, 0x96], PushImmediateByte(0x96));
    main(
        &[10, 0x21, 0x96, 0x45],
        LoadDirect8Word {
            address: 0x21,
            value: 0x4596,
        },
    );
    main(&[11, 0x96, 0x45], PushImmediateWord(0x4596));
    main(&[15, 0x96, 0x45], ReturnAndDeallocate(0x4596));
    for i in 0..4 {
        main(&[0x17, i], LoadRegisterFilePointer(i));
    }
    main(&[0x1a, 0x96, 0x45], JumpDirect16(0x4596));
    main(&[0x1b, 0x96, 0x45, 0x8f], JumpDirect24(0x8f4596));
    main(&[0x1c, 0x96, 0x45], CallDirect16(0x4596));
    main(&[0x1d, 0x96, 0x45, 0x8f], CallDirect24(0x8f4596));
    main(&[0x1e, 0xd5, 0xff], CallRelative(-43));
    for i in 0..8 {
        let r = reg(i);
        for (op, size, n, value) in [
            (0x20, Byte, 1, 0x96),
            (0x30, Word, 2, 0x4596),
            (0x40, Long, 4, 0x317a4596),
        ] {
            let bytes = [op | i, 0x96, 0x45, 0x7a, 0x31];
            main(
                &bytes[..=n],
                LoadCurrentImmediate {
                    destination: r,
                    size,
                    value,
                },
            );
        }
        for (push, pop, size) in [(0x28, 0x48, Word), (0x38, 0x58, Long)] {
            main(&[push | i], PushCurrent { source: r, size });
            main(
                &[pop | i],
                PopCurrent {
                    destination: r,
                    size,
                },
            );
        }
        main(&[0xf8 | i], SoftwareInterrupt(i));
    }
    for (c, condition) in (0..).zip(CC) {
        main(
            &[0x60 | c, 0xd5],
            JumpRelative {
                condition,
                displacement: -43,
            },
        );
        main(
            &[0x70 | c, 0xd5, 0xff],
            JumpRelativeLong {
                condition,
                displacement: -43,
            },
        );
    }
    main(
        &[0xf7, 0x11, 0x21, 0x22, 0x96, 0x33],
        LoadExtract {
            address: 0x21,
            value: 0x96,
            filler: [0x11, 0x22, 0x33],
        },
    );
}

// CPU900H-43 and -158. Hold current register 6 constant. Vary the
// complete memory prefix independently on both sides of LD.
#[test]
fn memory_address_fields() {
    use tlcs900h::{GeneralRegister, MemoryAddress::*, Step};
    let ld = |mode: u8, tail: &[u8], address| {
        for (off, size) in [(0, Byte), (16, Word), (32, Long)] {
            let mut bytes = vec![0x80 | off | mode];
            bytes.extend(tail);
            bytes.push(0x26);
            check::<Tlcs900H>(
                0,
                &bytes,
                I::SourceMemory(SourceMemoryOperation {
                    size,
                    source: address,
                    instruction: M::LoadToCurrent(reg(6)),
                }),
            );
            bytes[0] = 0xb0 | mode;
            *bytes.last_mut().unwrap() = 0x46 | off;
            check::<Tlcs900H>(
                0,
                &bytes,
                I::DestinationMemory(DestinationMemoryOperation {
                    destination: address,
                    instruction: D::LoadFromCurrent {
                        size,
                        source: reg(6),
                    },
                }),
            );
        }
    };
    for i in 0..8 {
        for d in i8::MIN..=i8::MAX {
            ld(
                8 | i,
                &[d as u8],
                CurrentDisplacement {
                    base: reg(i),
                    displacement: d,
                },
            );
        }
    }
    ld(0x40, &[0x73], Direct8(0x73));
    ld(0x41, &[0x73, 0xc1], Direct16(0xc173));
    ld(0x42, &[0x73, 0xc1, 0x58], Direct24(0x58c173));
    // CPU900H register code map. Prefixes 00..3f, d0..ff select
    // banked registers, previous/current banks and the index registers.
    let codes = (0..=0x3f).chain(0xd0..=0xff);
    for r in codes.clone().step_by(4) {
        let base = GeneralRegister::new(r).unwrap();
        ld(0x43, &[r], Register(base));
        ld(
            0x43,
            &[r | 1, 0xd5, 0xff],
            RegisterDisplacement {
                base,
                displacement: -43,
            },
        );
        for (z, step) in [(0, Step::One), (1, Step::Two), (2, Step::Four)] {
            ld(
                0x44,
                &[r | z],
                PreDecrement {
                    register: base,
                    step,
                },
            );
            ld(
                0x45,
                &[r | z],
                PostIncrement {
                    register: base,
                    step,
                },
            );
        }
        for j in codes.clone() {
            let index = GeneralRegister::new(j).unwrap();
            ld(0x43, &[3, r, j], IndexedByte { base, index });
            if j % 2 == 0 {
                ld(0x43, &[7, r, j], IndexedWord { base, index });
            }
        }
    }
}
