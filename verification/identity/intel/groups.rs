//! Intel 80386 PRM, Appendix A, pp. 414–416. Mod=01 avoids any
//! accumulator-specific spelling. Keep the displacement and immediate
//! distinct and use different operations in the same selector position.
use super::*;
use i386::{DescriptorOperation as Desc, UnaryOperation as Unary};

fn memory(mode: CodeMode, width: Width) -> Operand {
    let d = Displacement::Byte(-43);
    let ea = match mode {
        Code16 => EffectiveAddress::bits16(Address16Base::BpDi, d).unwrap(),
        Code32 => EffectiveAddress::bits32(Some(Ebx), None, d, false).unwrap(),
    };
    Operand::Memory(MemoryOperand::new(width, None, ea))
}

#[test]
fn arithmetic_groups() {
    use ShiftOperation::*;
    for mode in [Code16, Code32] {
        for operand_override in [false, true] {
            let c = Case {
                mode,
                operand_override,
                address_override: false,
            };
            let wide = (mode == Code32) ^ operand_override;
            for (w, width, immediate, tail) in [
                (0, Width::Byte, Immediate::Byte(0x8b), &[0x8b][..]),
                if wide {
                    (
                        1,
                        Width::Doubleword,
                        Immediate::Doubleword(0x8b501cf3),
                        &[0xf3, 0x1c, 0x50, 0x8b][..],
                    )
                } else {
                    (1, Width::Word, Immediate::Word(0x8b50), &[0x50, 0x8b][..])
                },
            ] {
                let m = memory(mode, width);
                let pair = |code, group: u8, op, extra: &[u8], other: Option<Operand>| {
                    let mut seq = vec![code, 0x43 | (group << 3), 0xd5];
                    seq.extend_from_slice(extra);
                    let mut args = vec![m.clone()];
                    args.extend(other);
                    c.pair(&seq, op, args);
                };
                for (group, op) in (0..).zip([
                    Binary::Add,
                    Binary::Or,
                    Binary::AddWithCarry,
                    Binary::SubtractWithBorrow,
                    Binary::And,
                    Binary::Subtract,
                    Binary::ExclusiveOr,
                    Binary::Compare,
                ]) {
                    pair(
                        0x80 | w,
                        group,
                        Op::Binary(op),
                        tail,
                        Some(Operand::Immediate(immediate)),
                    );
                    if w == 1 {
                        pair(
                            0x83,
                            group,
                            Op::Binary(op),
                            &[0x8b],
                            Some(Operand::Immediate(Immediate::SignExtendedByte(-117))),
                        );
                    }
                }
                for (group, op) in [
                    (0, RotateLeft),
                    (1, RotateRight),
                    (2, RotateThroughCarryLeft),
                    (3, RotateThroughCarryRight),
                    (4, ShiftLeft),
                    (5, ShiftRightLogical),
                    (7, ShiftRightArithmetic),
                ] {
                    pair(
                        0xc0 | w,
                        group,
                        Op::Shift(op),
                        &[5],
                        Some(Operand::Immediate(Immediate::Byte(5))),
                    );
                    pair(
                        0xd2 | w,
                        group,
                        Op::Shift(op),
                        &[],
                        Some(Operand::GeneralRegister(G::Byte(Cl))),
                    );
                    pair(
                        0xd0 | w,
                        group,
                        Op::Shift(op),
                        &[],
                        Some(Operand::Immediate(Immediate::Byte(1))),
                    );
                }
                pair(
                    0xf6 | w,
                    0,
                    Op::Binary(Binary::Test),
                    tail,
                    Some(Operand::Immediate(immediate)),
                );
                for (group, op) in (2..).zip([
                    Unary::Not,
                    Unary::Negate,
                    Unary::MultiplyUnsigned,
                    Unary::MultiplySigned,
                    Unary::DivideUnsigned,
                    Unary::DivideSigned,
                ]) {
                    pair(0xf6 | w, group, Op::Unary(op), &[], None);
                }
                pair(0xfe | w, 0, Op::Unary(Unary::Increment), &[], None);
                pair(0xfe | w, 1, Op::Unary(Unary::Decrement), &[], None);
                if w == 1 {
                    for (group, op) in [(2, Op::Call), (4, Op::Jump), (6, Op::Push)] {
                        pair(0xff, group, op, &[], None);
                    }
                }
            }
        }
    }
}

#[test]
fn system_and_bit_groups() {
    use Desc::*;
    for mode in [Code16, Code32] {
        let c = Case {
            mode,
            operand_override: false,
            address_override: false,
        };
        for (group, operation) in (0..).zip([
            StoreLocalDescriptorTable,
            StoreTaskRegister,
            LoadLocalDescriptorTable,
            LoadTaskRegister,
            VerifyRead,
            VerifyWrite,
        ]) {
            c.pair(
                &[0x0f, 0x00, 0x43 | group << 3, 0xd5],
                Op::Descriptor(operation),
                vec![memory(mode, Width::Word)],
            );
        }
        for (group, operation) in (0..).zip([
            StoreGlobalDescriptorTable,
            StoreInterruptDescriptorTable,
            LoadGlobalDescriptorTable,
            LoadInterruptDescriptorTable,
        ]) {
            c.pair(
                &[0x0f, 0x01, 0x43 | group << 3, 0xd5],
                Op::Descriptor(operation),
                vec![memory(mode, Width::PseudoDescriptor)],
            );
        }
        for (group, operation) in [
            (4, Op::StoreMachineStatusWord),
            (6, Op::LoadMachineStatusWord),
        ] {
            c.pair(
                &[0x0f, 0x01, 0x43 | group << 3, 0xd5],
                operation,
                vec![memory(mode, Width::Word)],
            );
        }
        let width = if mode == Code16 {
            Width::Word
        } else {
            Width::Doubleword
        };
        for (group, op) in (4..).zip([
            BitOperation::Test,
            BitOperation::TestAndSet,
            BitOperation::TestAndReset,
            BitOperation::TestAndComplement,
        ]) {
            c.pair(
                &[0x0f, 0xba, 0x43 | group << 3, 0xd5, 11],
                Op::Bit(op),
                vec![memory(mode, width), Operand::Immediate(Immediate::Byte(11))],
            );
        }
    }
}

#[test]
fn flags_widths_and_interrupts() {
    use Op::*;
    for mode in [Code16, Code32] {
        let c = Case {
            mode,
            operand_override: false,
            address_override: false,
        };
        for (op, operation) in [
            (0x27, DecimalAdjustAfterAddition),
            (0x2f, DecimalAdjustAfterSubtraction),
            (0x37, AsciiAdjustAfterAddition),
            (0x3f, AsciiAdjustAfterSubtraction),
            (0x60, PushAll),
            (0x61, PopAll),
            (0x90, NoOperation),
            (0x98, ConvertByteToWordOrDoubleword),
            (0x99, ConvertWordOrDoubleword),
            (0x9b, Wait),
            (0x9c, PushFlags),
            (0x9d, PopFlags),
            (0x9e, StoreAhIntoFlags),
            (0x9f, LoadFlagsIntoAh),
            (0xc3, ReturnNear),
            (0xc9, Leave),
            (0xcb, ReturnFar),
            (0xce, InterruptOnOverflow),
            (0xcf, InterruptReturn),
            (0xd7, Translate),
            (0xf4, Halt),
            (0xf5, ComplementCarry),
            (0xf8, ClearCarry),
            (0xf9, SetCarry),
            (0xfa, ClearInterrupt),
            (0xfb, SetInterrupt),
            (0xfc, ClearDirection),
            (0xfd, SetDirection),
        ] {
            c.pair(&[op], operation, vec![]);
        }
        c.pair(&[0x0f, 0x06], ClearTaskSwitched, vec![]);
        for (op, operation) in [(0xc2, ReturnNear), (0xca, ReturnFar)] {
            c.pair(
                &[op, 0xf9, 0x52],
                operation,
                vec![Operand::Immediate(Immediate::Word(0x52f9))],
            );
        }
        c.pair(
            &[0xc8, 0xf9, 0x52, 23],
            Enter,
            vec![
                Operand::Immediate(Immediate::Word(0x52f9)),
                Operand::Immediate(Immediate::Byte(23)),
            ],
        );
        for (op, operation) in [
            (0xd4, AsciiAdjustAfterMultiply),
            (0xd5, AsciiAdjustBeforeDivision),
        ] {
            c.pair(
                &[op, 10],
                operation,
                vec![Operand::Immediate(Immediate::Byte(10))],
            );
        }
        c.pair(
            &[0xcd, 0xa7],
            Interrupt,
            vec![Operand::Immediate(Immediate::Byte(0xa7))],
        );
    }
}

#[test]
fn far_transfers_ports_and_loop_conditions() {
    use i386::{FarPointer as Ptr, LoopCondition::*, RelativeDisplacement as Rel};
    for mode in [Code16, Code32] {
        for operand_override in [false, true] {
            let c = Case {
                mode,
                operand_override,
                address_override: false,
            };
            let wide = (mode == Code32) ^ operand_override;
            for (code, op) in [(0x9a, Op::Call), (0xea, Op::Jump)] {
                if wide {
                    c.pair(
                        &[code, 0xf1, 0x93, 0x45, 0x81, 0x70, 0x0c],
                        op,
                        vec![Operand::FarPointer(Ptr::Doubleword {
                            segment: 0x0c70,
                            offset: 0x8145_93f1,
                        })],
                    );
                } else {
                    c.pair(
                        &[code, 0xf1, 0x93, 0x70, 0x0c],
                        op,
                        vec![Operand::FarPointer(Ptr::Word {
                            segment: 0x0c70,
                            offset: 0x93f1,
                        })],
                    );
                }
            }
            for (code, op) in [(0xe8, Op::Call), (0xe9, Op::Jump)] {
                if wide {
                    c.pair(
                        &[code, 0xf1, 0x93, 0x45, 0x81],
                        op,
                        vec![Operand::Relative(Rel::Doubleword(0x8145_93f1u32 as i32))],
                    );
                } else {
                    c.pair(
                        &[code, 0xf1, 0x93],
                        op,
                        vec![Operand::Relative(Rel::Word(0x93f1u16 as i16))],
                    );
                }
            }
            for (w, acc) in [
                (0, G::Byte(Al)),
                (
                    1,
                    if wide {
                        G::Doubleword(Eax)
                    } else {
                        G::Word(Ax)
                    },
                ),
            ] {
                let a = Operand::GeneralRegister(acc);
                let immediate = Operand::Immediate(Immediate::Byte(0xd7));
                let dx = Operand::GeneralRegister(G::Word(Dx));
                c.pair(
                    &[0xe4 | w, 0xd7],
                    Op::Input,
                    vec![a.clone(), immediate.clone()],
                );
                c.pair(&[0xe6 | w, 0xd7], Op::Output, vec![immediate, a.clone()]);
                c.pair(&[0xec | w], Op::Input, vec![a.clone(), dx.clone()]);
                c.pair(&[0xee | w], Op::Output, vec![dx, a]);
            }
            for (code, op) in [
                (0xe0, Op::Loop(NotEqual)),
                (0xe1, Op::Loop(Equal)),
                (0xe2, Op::Loop(Always)),
                (0xe3, Op::JumpCounterZero),
                (0xeb, Op::Jump),
            ] {
                c.pair(&[code, 0xd7], op, vec![Operand::Relative(Rel::Byte(-41))]);
            }
        }
    }
}
