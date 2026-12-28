//! Motorola M68000 PRM §4. Generate instructions by addressing class,
//! without looking up a production decode result to decide membership.
use super::*;
use m68000::{
    BranchDisplacement as Disp, BranchKind, Condition, DataDirection, ExchangeRegisters as X,
    ExtendSize, UserStackPointerDirection as Usp,
};

const SIZES: [(u16, Size); 3] = [(0, Size::Byte), (0x40, Size::Word), (0x80, Size::Long)];
const CONDITIONS: [Condition; 16] = {
    use Condition::*;
    [
        True,
        False,
        High,
        LowOrSame,
        CarryClear,
        CarrySet,
        NotEqual,
        Equal,
        OverflowClear,
        OverflowSet,
        Plus,
        Minus,
        GreaterOrEqual,
        LessThan,
        GreaterThan,
        LessOrEqual,
    ]
};

pub(super) fn branches_and_registers(pair: &mut Emit<'_>) {
    for (c, condition) in (0..).zip(CONDITIONS) {
        let kind = match c {
            0 => BranchKind::Always,
            1 => BranchKind::Subroutine,
            _ => BranchKind::Conditional(condition),
        };
        // 0xff means -1 on MC68000. Only 0x00 takes an extension word.
        let base = 0x6000 | c << 8;
        pair(
            base,
            &[0xd18c],
            I::Branch {
                kind,
                displacement: Disp::Word(0xd18cu16 as i16),
            },
        );
        for d in 1..=255 {
            pair(
                base | d,
                &[],
                I::Branch {
                    kind,
                    displacement: Disp::Byte(d as i8),
                },
            );
        }
        for (n, register) in (0..).zip(D) {
            pair(
                0x50c8 | c << 8 | n,
                &[0xffe4],
                I::DecrementBranch {
                    condition,
                    register,
                    displacement: -28,
                },
            );
        }
        pair(0x4e40 | c, &[], I::Trap { vector: c as u8 });
    }
    for (op, inst) in [
        (0x4afc, I::Illegal),
        (0x4e70, I::Reset),
        (0x4e71, I::Nop),
        (0x4e73, I::ReturnFromException),
        (0x4e75, I::ReturnFromSubroutine),
        (0x4e76, I::TrapOnOverflow),
        (0x4e77, I::ReturnAndRestore),
    ] {
        pair(op, &[], inst);
    }
    pair(0x4e72, &[0x2700], I::Stop { status: 0x2700 });
    for (op, inst) in [
        (0x003c, I::OrImmediateToConditionCode(0x13)),
        (0x023c, I::AndImmediateToConditionCode(0x13)),
        (0x0a3c, I::ExclusiveOrImmediateToConditionCode(0x13)),
    ] {
        pair(op, &[0x13], inst);
    }
    for (op, inst) in [
        (0x007c, I::OrImmediateToStatus(0x2513)),
        (0x027c, I::AndImmediateToStatus(0x2513)),
        (0x0a7c, I::ExclusiveOrImmediateToStatus(0x2513)),
    ] {
        pair(op, &[0x2513], inst);
    }
    for (x, (dx, ax)) in (0..).zip(D.into_iter().zip(A)) {
        pair(0x4840 | x, &[], I::Swap { register: dx });
        pair(
            0x4880 | x,
            &[],
            I::Extend {
                size: ExtendSize::ByteToWord,
                register: dx,
            },
        );
        pair(
            0x48c0 | x,
            &[],
            I::Extend {
                size: ExtendSize::WordToLong,
                register: dx,
            },
        );
        pair(
            0x4e50 | x,
            &[0xffd8],
            I::Link {
                register: ax,
                displacement: -40,
            },
        );
        pair(0x4e58 | x, &[], I::Unlink { register: ax });
        pair(
            0x4e60 | x,
            &[],
            I::MoveUserStackPointer {
                direction: Usp::AddressRegisterToUserStackPointer,
                register: ax,
            },
        );
        pair(
            0x4e68 | x,
            &[],
            I::MoveUserStackPointer {
                direction: Usp::UserStackPointerToAddressRegister,
                register: ax,
            },
        );
        for imm in 0..=255 {
            pair(
                0x7000 | x << 9 | imm,
                &[],
                I::MoveQuick {
                    immediate: imm as i8,
                    destination: dx,
                },
            );
        }
        for (y, (dy, ay)) in (0..).zip(D.into_iter().zip(A)) {
            let fields = x << 9 | y;
            // Same-class EXG is symmetric. The profile puts Rx in
            // destination and Ry in source. Mixed EXG fixes Rx to Dn.
            for (op, registers) in [
                (
                    0xc140,
                    X::Data {
                        destination: dx,
                        source: dy,
                    },
                ),
                (
                    0xc148,
                    X::Address {
                        destination: ax,
                        source: ay,
                    },
                ),
                (
                    0xc188,
                    X::DataAddress {
                        data: dx,
                        address: ay,
                    },
                ),
            ] {
                pair(op | fields, &[], I::Exchange { registers });
            }
            for (s, size) in SIZES {
                pair(
                    0xb108 | s | fields,
                    &[],
                    I::CompareMemory {
                        size,
                        source: ay,
                        destination: ax,
                    },
                );
                for (bit, operands) in [
                    (
                        0,
                        RegisterPair::Data {
                            source: dy,
                            destination: dx,
                        },
                    ),
                    (
                        8,
                        RegisterPair::AddressPredecrement {
                            source: ay,
                            destination: ax,
                        },
                    ),
                ] {
                    pair(
                        0x9100 | s | fields | bit,
                        &[],
                        I::SubtractExtend { size, operands },
                    );
                    pair(
                        0xd100 | s | fields | bit,
                        &[],
                        I::AddExtend { size, operands },
                    );
                }
            }
        }
    }
}

fn value(size: Size) -> (Immediate, Vec<u16>) {
    match size {
        Size::Byte => (Immediate::Byte(0xb7), vec![0xb7]),
        Size::Word => (Immediate::Word(0xb731), vec![0xb731]),
        Size::Long => (Immediate::Long(0xb731_2d56), vec![0xb731, 0x2d56]),
    }
}

pub(super) fn addresses(pair: &mut Emit<'_>) {
    for (s, size) in SIZES {
        let (imm, tail) = value(size);
        let mut operands = locations(true);
        operands.push((7, 4, Ea::Immediate(imm), tail));
        for (mode, n, ea, ext) in operands {
            let field = mode << 3 | n;
            if mode == 1 && size == Size::Byte {
                continue;
            }
            let data = mode != 1;
            let alterable = field <= 0x39;
            let memory = alterable && mode >= 2;
            if alterable && data {
                alterable_data(pair, field, ea, &ext, s, size);
            }
            if size == Size::Byte && data {
                bit_numbers(pair, field, ea, &ext, alterable);
            }
            if size == Size::Word {
                control_and_status(pair, field, ea, &ext);
            }
            for (x, (dx, ax)) in (0..).zip(D.into_iter().zip(A)) {
                let bits = x << 9 | field;
                let mut issue = |op, inst| pair(op | bits, &ext, inst);
                let form = |direction, base| match base {
                    0x8000 => I::Or {
                        size,
                        direction,
                        data_register: dx,
                        effective_address: ea,
                    },
                    0x9000 => I::Subtract {
                        size,
                        direction,
                        data_register: dx,
                        effective_address: ea,
                    },
                    0xc000 => I::And {
                        size,
                        direction,
                        data_register: dx,
                        effective_address: ea,
                    },
                    0xd000 => I::Add {
                        size,
                        direction,
                        data_register: dx,
                        effective_address: ea,
                    },
                    _ => unreachable!(),
                };
                for base in [0x8000, 0x9000, 0xc000, 0xd000] {
                    if data || matches!(base, 0x9000 | 0xd000) {
                        issue(base | s, form(DataDirection::ToDataRegister, base));
                    }
                    if memory {
                        issue(
                            base | 0x100 | s,
                            form(DataDirection::ToEffectiveAddress, base),
                        );
                    }
                }
                issue(
                    0xb000 | s,
                    I::Compare {
                        size,
                        source: ea,
                        destination: dx,
                    },
                );
                if alterable {
                    let immediate = if x == 0 { 8 } else { x as u8 };
                    issue(
                        0x5000 | s,
                        I::AddQuick {
                            size,
                            immediate,
                            destination: ea,
                        },
                    );
                    issue(
                        0x5100 | s,
                        I::SubtractQuick {
                            size,
                            immediate,
                            destination: ea,
                        },
                    );
                    if data {
                        issue(
                            0xb100 | s,
                            I::ExclusiveOr {
                                size,
                                source: dx,
                                destination: ea,
                            },
                        );
                    }
                }
                if size != Size::Byte {
                    let (bit, size) = if size == Size::Word {
                        (0, AddressSize::Word)
                    } else {
                        (0x100, AddressSize::Long)
                    };
                    issue(
                        0x90c0 | bit,
                        I::SubtractAddress {
                            size,
                            source: ea,
                            destination: ax,
                        },
                    );
                    issue(
                        0xb0c0 | bit,
                        I::CompareAddress {
                            size,
                            source: ea,
                            destination: ax,
                        },
                    );
                    issue(
                        0xd0c0 | bit,
                        I::AddAddress {
                            size,
                            source: ea,
                            destination: ax,
                        },
                    );
                }
                if data && size == Size::Word {
                    issue(
                        0x4180,
                        I::Check {
                            source: ea,
                            destination: dx,
                        },
                    );
                    issue(
                        0x80c0,
                        I::Divide {
                            sign: DivisionSign::Unsigned,
                            source: ea,
                            destination: dx,
                        },
                    );
                    issue(
                        0x81c0,
                        I::Divide {
                            sign: DivisionSign::Signed,
                            source: ea,
                            destination: dx,
                        },
                    );
                    issue(
                        0xc0c0,
                        I::Multiply {
                            sign: MultiplicationSign::Unsigned,
                            source: ea,
                            destination: dx,
                        },
                    );
                    issue(
                        0xc1c0,
                        I::Multiply {
                            sign: MultiplicationSign::Signed,
                            source: ea,
                            destination: dx,
                        },
                    );
                }
            }
        }
    }
}

fn alterable_data(
    pair: &mut Emit<'_>,
    field: u16,
    destination: Ea,
    ext: &[u16],
    s: u16,
    size: Size,
) {
    let (immediate, mut tail) = value(size);
    tail.extend_from_slice(ext);
    for (op, inst) in [
        (
            0x0000,
            I::OrImmediate {
                size,
                immediate,
                destination,
            },
        ),
        (
            0x0200,
            I::AndImmediate {
                size,
                immediate,
                destination,
            },
        ),
        (
            0x0400,
            I::SubtractImmediate {
                size,
                immediate,
                destination,
            },
        ),
        (
            0x0600,
            I::AddImmediate {
                size,
                immediate,
                destination,
            },
        ),
        (
            0x0a00,
            I::ExclusiveOrImmediate {
                size,
                immediate,
                destination,
            },
        ),
        (
            0x0c00,
            I::CompareImmediate {
                size,
                immediate,
                destination,
            },
        ),
    ] {
        pair(op | s | field, &tail, inst);
    }
    for (op, inst) in [
        (0x4000, I::NegateExtend { size, destination }),
        (0x4200, I::Clear { size, destination }),
        (0x4400, I::Negate { size, destination }),
        (0x4600, I::Not { size, destination }),
        (
            0x4a00,
            I::Test {
                size,
                source: destination,
            },
        ),
    ] {
        pair(op | s | field, ext, inst);
    }
    if size != Size::Byte {
        return;
    }
    for (op, inst) in [
        (0x40c0, I::MoveFromStatus { destination }),
        (0x4800, I::NegateDecimal { destination }),
        (0x4ac0, I::TestAndSet { destination }),
    ] {
        pair(op | field, ext, inst);
    }
    for (c, condition) in (0..).zip(CONDITIONS) {
        pair(
            0x50c0 | c << 8 | field,
            ext,
            I::SetCondition {
                condition,
                destination,
            },
        );
    }
    if field >= 0x10 {
        for (code, operation) in (0..).zip([
            ShiftOperation::Arithmetic,
            ShiftOperation::Logical,
            ShiftOperation::RotateWithExtend,
            ShiftOperation::Rotate,
        ]) {
            for (bit, direction) in [(0, ShiftDirection::Right), (0x100, ShiftDirection::Left)] {
                pair(
                    0xe0c0 | code << 9 | bit | field,
                    ext,
                    I::ShiftMemory {
                        operation,
                        direction,
                        destination,
                    },
                );
            }
        }
    }
}

fn bit_numbers(pair: &mut Emit<'_>, field: u16, destination: Ea, ext: &[u16], alterable: bool) {
    use BitOperation::*;
    for (code, operation) in (0..).zip([Test, Change, Clear, Set]) {
        if operation != Test && !alterable {
            continue;
        }
        let fields = code << 6 | field;
        // Only the dynamic form of BTST can test immediate data.
        if field != 0x3c {
            let mut tail = vec![5];
            tail.extend_from_slice(ext);
            pair(
                0x0800 | fields,
                &tail,
                I::Bit {
                    operation,
                    bit_number: BitNumber::Immediate(5),
                    destination,
                },
            );
        }
        for (x, r) in (0..).zip(D) {
            pair(
                0x0100 | x << 9 | fields,
                ext,
                I::Bit {
                    operation,
                    bit_number: BitNumber::DataRegister(r),
                    destination,
                },
            );
        }
    }
}

fn control_and_status(pair: &mut Emit<'_>, field: u16, source: Ea, ext: &[u16]) {
    let mode = field >> 3;
    if mode != 1 {
        pair(0x44c0 | field, ext, I::MoveToConditionCode { source });
        pair(0x46c0 | field, ext, I::MoveToStatus { source });
    }
    let control = matches!(mode, 2 | 5 | 6) || (0x38..=0x3b).contains(&field);
    if control {
        pair(0x4840 | field, ext, I::PushEffectiveAddress { source });
        pair(0x4e80 | field, ext, I::JumpSubroutine { target: source });
        pair(0x4ec0 | field, ext, I::Jump { target: source });
        for (x, destination) in (0..).zip(A) {
            pair(
                0x41c0 | x << 9 | field,
                ext,
                I::LoadEffectiveAddress {
                    source,
                    destination,
                },
            );
        }
    }
    for (op, direction, allowed) in [
        (
            0x4880,
            Multiple::RegistersToMemory,
            mode == 4 || control && field <= 0x39,
        ),
        (0x4c80, Multiple::MemoryToRegisters, mode == 3 || control),
    ] {
        if !allowed {
            continue;
        }
        // D1,D5,A0,A6. Predecrement reverses the transfer list on the wire.
        let registers = RegisterMask::from_bits(0x4122);
        let mut tail = vec![if mode == 4 { 0x4482 } else { 0x4122 }];
        tail.extend_from_slice(ext);
        for (s, size) in [(0, AddressSize::Word), (0x40, AddressSize::Long)] {
            pair(
                op | s | field,
                &tail,
                I::MoveMultiple {
                    size,
                    direction,
                    registers,
                    effective_address: source,
                },
            );
        }
    }
}
