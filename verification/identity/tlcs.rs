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
    let cc = [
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
        for (code, cond) in (0..).zip(cc) {
            d(0xd0 | code, D::Jump(cond));
            d(0xe0 | code, D::Call(cond));
            if i == 0 {
                d(0xf0 | code, D::Return(cond));
            }
        }
    }
}
