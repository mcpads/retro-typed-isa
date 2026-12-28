//! NEC VR4300 U10504EJ7V0UM00, Figure 16-1 and §17.6. Allegrex
//! extension encodings cross-checked with PSPDEV gas at 1bf9b3f9.
//! https://github.com/pspdev/binutils-gdb/blob/1bf9b3f9be9d82cc89374ca916cd4e8e6115dcf8/opcodes/mips-opc.c
use super::check;
use vr4300::{GeneralRegister as G, Instruction as I, Vr4300Fr0, Vr4300Fr1};

fn vr(word: u32, instruction: I) {
    let bytes = word.to_be_bytes();
    check::<Vr4300Fr0>(0x8000_0000, &bytes, instruction);
    check::<Vr4300Fr1>(0x8000_0000, &bytes, instruction);
}

#[test]
fn vr4300_integer_fields() {
    use vr4300::{MultiplyDivideOperation as M, ShiftOperation::*, ThreeRegisterOperation::*};
    let destination = G::new(17).unwrap();
    for s in 0..32u32 {
        let left = G::new(s as u8).unwrap();
        for t in 0..32u32 {
            let right = G::new(t as u8).unwrap();
            let pair = s << 21 | t << 16;
            for (fun, operation) in [
                (0x20, Add),
                (0x21, AddUnsigned),
                (0x22, Subtract),
                (0x23, SubtractUnsigned),
                (0x24, And),
                (0x25, Or),
                (0x26, ExclusiveOr),
                (0x27, Nor),
                (0x2a, SetLessThan),
                (0x2b, SetLessThanUnsigned),
                (0x2c, DoublewordAdd),
                (0x2d, DoublewordAddUnsigned),
                (0x2e, DoublewordSubtract),
                (0x2f, DoublewordSubtractUnsigned),
            ] {
                vr(
                    pair | 17 << 11 | fun,
                    I::ThreeRegister {
                        operation,
                        destination,
                        left,
                        right,
                    },
                );
            }
            for (fun, operation) in [
                (0x18, M::Multiply),
                (0x19, M::MultiplyUnsigned),
                (0x1a, M::Divide),
                (0x1b, M::DivideUnsigned),
                (0x1c, M::DoublewordMultiply),
                (0x1d, M::DoublewordMultiplyUnsigned),
                (0x1e, M::DoublewordDivide),
                (0x1f, M::DoublewordDivideUnsigned),
            ] {
                vr(
                    pair | fun,
                    I::MultiplyDivide {
                        operation,
                        left,
                        right,
                    },
                );
            }
            for (fun, operation) in [
                (4, LeftLogical),
                (6, RightLogical),
                (7, RightArithmetic),
                (0x14, DoublewordLeftLogical),
                (0x16, DoublewordRightLogical),
                (0x17, DoublewordRightArithmetic),
            ] {
                vr(
                    pair | 17 << 11 | fun,
                    I::ShiftVariable {
                        operation,
                        destination,
                        source: right,
                        amount_register: left,
                    },
                );
            }
            // In the immediate forms s supplies sa, not a GPR number.
            for (fun, operation, high) in [
                (0, LeftLogical, 0),
                (2, RightLogical, 0),
                (3, RightArithmetic, 0),
                (0x38, DoublewordLeftLogical, 0),
                (0x3a, DoublewordRightLogical, 0),
                (0x3b, DoublewordRightArithmetic, 0),
                (0x3c, DoublewordLeftLogical, 32),
                (0x3e, DoublewordRightLogical, 32),
                (0x3f, DoublewordRightArithmetic, 32),
            ] {
                vr(
                    t << 16 | 17 << 11 | s << 6 | fun,
                    I::ShiftImmediate {
                        operation,
                        destination,
                        source: right,
                        amount: high + s as u8,
                    },
                );
            }
        }
    }
}

#[test]
fn vr4300_memory_register_classes() {
    use vr4300::{
        Coprocessor2Register, CoprocessorMemoryOperation as C,
        CoprocessorMemoryRegister::{Coprocessor2, FloatingPoint},
        FloatingRegister,
        MemoryOperation::*,
    };
    for s in 0..32u32 {
        let base = G::new(s as u8).unwrap();
        for t in 0..32u32 {
            let register = G::new(t as u8).unwrap();
            for offset in [i16::MIN, -37, 0, 0x1234, i16::MAX] {
                let fields = s << 21 | t << 16 | u32::from(offset as u16);
                for (op, operation) in [
                    (0x1a, LoadDoublewordLeft),
                    (0x1b, LoadDoublewordRight),
                    (0x20, LoadByte),
                    (0x21, LoadHalfword),
                    (0x22, LoadWordLeft),
                    (0x23, LoadWord),
                    (0x24, LoadByteUnsigned),
                    (0x25, LoadHalfwordUnsigned),
                    (0x26, LoadWordRight),
                    (0x27, LoadWordUnsigned),
                    (0x28, StoreByte),
                    (0x29, StoreHalfword),
                    (0x2a, StoreWordLeft),
                    (0x2b, StoreWord),
                    (0x2c, StoreDoublewordLeft),
                    (0x2d, StoreDoublewordRight),
                    (0x2e, StoreWordRight),
                    (0x30, LoadLinked),
                    (0x34, LoadLinkedDoubleword),
                    (0x37, LoadDoubleword),
                    (0x38, StoreConditional),
                    (0x3c, StoreConditionalDoubleword),
                    (0x3f, StoreDoubleword),
                ] {
                    vr(
                        op << 26 | fields,
                        I::Memory {
                            operation,
                            register,
                            base,
                            offset,
                        },
                    );
                }
                for (cop, register) in [
                    (1, FloatingPoint(FloatingRegister::new(t as u8).unwrap())),
                    (2, Coprocessor2(Coprocessor2Register::new(t as u8).unwrap())),
                ] {
                    for (op, operation) in [
                        (0x30, C::LoadWord),
                        (0x34, C::LoadDoubleword),
                        (0x38, C::StoreWord),
                        (0x3c, C::StoreDoubleword),
                    ] {
                        let raw = ((op + cop) << 26 | fields).to_be_bytes();
                        let ins = I::CoprocessorMemory {
                            operation,
                            register,
                            base,
                            offset,
                        };
                        check::<Vr4300Fr1>(0x8000_0000, &raw, ins);
                        if cop == 2 || op & 4 == 0 || t % 2 == 0 {
                            check::<Vr4300Fr0>(0x8000_0000, &raw, ins);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn allegrex_bit_positions_and_transforms() {
    use allegrex::{
        Allegrex, BitCountOperation::*, BitFieldOperation::*, ByteTransformOperation::*,
        GeneralRegister as R, Instruction as A,
    };
    let pair = |word: u32, inst| check::<Allegrex>(0x0880_0000, &word.to_le_bytes(), inst);
    for src in 0..32u32 {
        let source = R::new(src as u8).unwrap();
        for dst in 0..32u32 {
            let destination = R::new(dst as u8).unwrap();
            for (op, operation) in [(0x16, LeadingZeros), (0x17, LeadingOnes)] {
                pair(
                    src << 21 | dst << 11 | op,
                    A::BitCount {
                        operation,
                        destination,
                        source,
                    },
                );
            }
            for (op, operation) in [
                (0x00a0, SwapBytesWithinHalfwords),
                (0x00e0, SwapBytesWithinWord),
                (0x0420, SignExtendByte),
                (0x0520, ReverseBits),
                (0x0620, SignExtendHalfword),
            ] {
                pair(
                    0x7c00_0000 | src << 16 | dst << 11 | op,
                    A::ByteTransform {
                        operation,
                        destination,
                        source,
                    },
                );
            }
        }
        // Distinct operands for every nonempty [low, high] within a word.
        let dst = (src + 17) % 32;
        let destination = R::new(dst as u8).unwrap();
        for low in 0..32u32 {
            for high in low..32 {
                let fields = 0x7c00_0000 | src << 21 | dst << 16 | low << 6;
                for (bits, operation) in [((high - low) << 11, Extract), (high << 11 | 4, Insert)] {
                    pair(
                        fields | bits,
                        A::BitField {
                            operation,
                            destination,
                            source,
                            position: low as u8,
                            size: (high - low + 1) as u8,
                        },
                    );
                }
            }
        }
    }
}
