//! ARM DDI 0100I, A3/A4 and A6/A7. Field numbering follows the
//! architecture diagrams. Use an interior PC for signed displacements.
use super::check;
use arm7tdmi::{
    Arm7TdmiArm, Arm7TdmiThumb, ArmInstruction as A, Condition as C, DataOperation as Op,
    ImmediateShift, LowRegister, Operand2, Register, ShiftKind as Shift, ThumbAddOperand,
    ThumbAluOperation as Alu, ThumbHighOperation as High, ThumbImmediateOperation as Imm,
    ThumbInstruction as T, ThumbRegisterList as List, ThumbTransferOperation as Transfer,
    ThumbTransferWidth as Width,
};
use arm946e_s::{
    Arm946EsArm, Arm946EsThumb, ArmInstruction as A5, HalfwordSelection::*, SaturatingOperation,
    ThumbInstruction as T5,
};

const PC: u32 = 0x0400_0000;
const CONDITIONS: [C; 15] = [
    C::Equal,
    C::NotEqual,
    C::CarrySet,
    C::CarryClear,
    C::Negative,
    C::PositiveOrZero,
    C::Overflow,
    C::NoOverflow,
    C::UnsignedHigher,
    C::UnsignedLowerOrSame,
    C::SignedGreaterOrEqual,
    C::SignedLessThan,
    C::SignedGreaterThan,
    C::SignedLessOrEqual,
    C::Always,
];
fn low(n: u16) -> LowRegister {
    LowRegister::new(n as u8).unwrap()
}
fn reg(n: u16) -> Register {
    Register::new(n as u8).unwrap()
}

fn thumb_words(mut thumb: impl FnMut(u16, T), mut extension: impl FnMut(u16, T5)) {
    use Alu::*;
    let ops = [
        And,
        ExclusiveOr,
        LogicalShiftLeft,
        LogicalShiftRight,
        ArithmeticShiftRight,
        AddWithCarry,
        SubtractWithCarry,
        RotateRight,
        Test,
        Negate,
        Compare,
        CompareNegative,
        Or,
        Multiply,
        BitClear,
        MoveNot,
    ];
    let transfers = [
        Transfer::StoreWord,
        Transfer::StoreHalfword,
        Transfer::StoreByte,
        Transfer::LoadSignedByte,
        Transfer::LoadWord,
        Transfer::LoadHalfword,
        Transfer::LoadByte,
        Transfer::LoadSignedHalfword,
    ];
    for d in 0..8 {
        for s in 0..8 {
            let dst_src = s << 3 | d;
            let (destination, source) = (low(d), low(s));
            for (code, operation) in (0..).zip(ops) {
                // Pre-v6 MUL requires distinct Rd and Rm.
                if operation != Multiply || s != d {
                    thumb(
                        0x4000 | code << 6 | dst_src,
                        T::Alu {
                            operation,
                            destination,
                            source,
                        },
                    );
                }
            }
            for n in 0..8 {
                let fields = n << 6 | dst_src;
                for (code, operation) in (0..).zip(transfers) {
                    thumb(
                        0x5000 | code << 9 | fields,
                        T::RegisterTransfer {
                            operation,
                            destination,
                            base: source,
                            offset: low(n),
                        },
                    );
                }
                for subtract in [false, true] {
                    for (bit, operand) in [
                        (0, ThumbAddOperand::Register(low(n))),
                        (0x400, ThumbAddOperand::Immediate(n as u8)),
                    ] {
                        thumb(
                            0x1800 | bit | u16::from(subtract) << 9 | fields,
                            T::AddSubtract {
                                subtract,
                                destination,
                                source,
                                operand,
                            },
                        );
                    }
                }
            }
            for n in 0..32 {
                let fields = n << 6 | dst_src;
                for (code, kind) in (0..).zip([
                    Shift::LogicalLeft,
                    Shift::LogicalRight,
                    Shift::ArithmeticRight,
                ]) {
                    let amount = if n == 0 && code != 0 { 32 } else { n as u8 };
                    thumb(
                        code << 11 | fields,
                        T::ShiftImmediate {
                            kind,
                            destination,
                            source,
                            amount,
                        },
                    );
                }
                for (base, width, scale) in [
                    (0x6000, Width::Word, 4),
                    (0x7000, Width::Byte, 1),
                    (0x8000, Width::Halfword, 2),
                ] {
                    for load in [false, true] {
                        thumb(
                            base | u16::from(load) << 11 | fields,
                            T::ImmediateTransfer {
                                load,
                                width,
                                destination,
                                base: source,
                                offset: n as u8 * scale,
                            },
                        );
                    }
                }
            }
        }
    }
    for m in 0..16 {
        thumb(0x4700 | m << 3, T::BranchExchange { source: reg(m) });
        if m != 15 {
            extension(
                0x4780 | m << 3,
                T5::BranchLinkExchangeRegister { target: reg(m) },
            );
        }
        for d in 0..16 {
            if d < 8 && m < 8 {
                continue;
            }
            for (code, operation) in (0..).zip([High::Add, High::Compare, High::Move]) {
                if d == 15 && operation == High::Compare {
                    continue;
                }
                let fields = (d & 8) << 4 | m << 3 | (d & 7);
                thumb(
                    0x4400 | code << 8 | fields,
                    T::HighRegister {
                        operation,
                        destination: reg(d),
                        source: reg(m),
                    },
                );
            }
        }
    }

    for x in 0..256u16 {
        for d in 0..8 {
            let fields = d << 8 | x;
            let register = low(d);
            for (op, operation) in (0..).zip([Imm::Move, Imm::Compare, Imm::Add, Imm::Subtract]) {
                thumb(
                    0x2000 | op << 11 | fields,
                    T::Immediate {
                        operation,
                        register,
                        immediate: x as u8,
                    },
                );
            }
            thumb(
                0x4800 | fields,
                T::PcRelativeLoad {
                    destination: register,
                    offset: x * 4,
                },
            );
            for high in [false, true] {
                let h = u16::from(high) << 11;
                thumb(
                    0x9000 | h | fields,
                    T::SpRelativeTransfer {
                        load: high,
                        register,
                        offset: x * 4,
                    },
                );
                thumb(
                    0xa000 | h | fields,
                    T::LoadAddress {
                        from_sp: high,
                        destination: register,
                        offset: x * 4,
                    },
                );
                // In STMIA with Rb in the list it must be the first register.
                if x != 0 && (high || x & (1 << d) == 0 || x.trailing_zeros() == u32::from(d)) {
                    thumb(
                        0xc000 | h | fields,
                        T::MultipleTransfer {
                            load: high,
                            base: register,
                            registers: List::new(x as u8).unwrap(),
                        },
                    );
                }
            }
        }
        for extra in [false, true] {
            if extra || x != 0 {
                let registers = if x == 0 {
                    List::EMPTY
                } else {
                    List::new(x as u8).unwrap()
                };
                let fields = u16::from(extra) << 8 | x;
                thumb(
                    0xb400 | fields,
                    T::Push {
                        registers,
                        link: extra,
                    },
                );
                thumb(
                    0xbc00 | fields,
                    T::Pop {
                        registers,
                        program_counter: extra,
                    },
                );
            }
        }
        thumb(
            0xb000 | x,
            T::AddStackPointer {
                subtract: x >= 128,
                offset: (x % 128) * 4,
            },
        );
        extension(0xbe00 | x, T5::Breakpoint { comment: x as u8 });
        for (code, condition) in (0..14).zip(CONDITIONS) {
            thumb(
                0xd000 | code << 8 | x,
                T::ConditionalBranch {
                    condition,
                    displacement: i16::from(x as i8) * 2,
                },
            );
        }
        thumb(0xdf00 | x, T::SoftwareInterrupt { comment: x as u8 });
    }
    for n in -1024i16..1024 {
        thumb(
            0xe000 | (n as u16 & 0x7ff),
            T::UnconditionalBranch {
                displacement: n * 2,
            },
        );
    }
}

// DDI 0100I A6. A single halfword never suffices for BL or BLX (1).
// These words are tested as incomplete inputs here. The full displacement
// products are in verification/modes/arm.rs.
#[test]
fn thumb_first_halfwords() {
    use typed_isa_core::TypedIsa;
    let mut shared = vec![None; 65536];
    let mut extra = vec![None; 65536];
    thumb_words(
        |word, i| assert!(shared[word as usize].replace(i).is_none()),
        |word, i| assert!(extra[word as usize].replace(i).is_none()),
    );
    assert_eq!(shared.iter().flatten().count(), 55077);
    assert_eq!(extra.iter().flatten().count(), 256 + 15);
    for word in 0..=u16::MAX {
        let bytes = word.to_le_bytes();
        let common = shared[word as usize];
        let extension = extra[word as usize];
        assert!(common.is_none() || extension.is_none());
        for pc in [PC, PC + 2] {
            // Only BX PC reads PC as an exchange operand.
            let aligned = pc == PC || word != 0x4778;
            if let Some(i) = common.filter(|_| aligned) {
                check::<Arm7TdmiThumb>(pc, &bytes, i);
            } else {
                assert!(
                    Arm7TdmiThumb::decode_one(&bytes, &pc).is_err(),
                    "v4T {word:04x} at {pc:x}"
                );
            }
            if let Some(i) = common.map(T5::Armv4T).or(extension).filter(|_| aligned) {
                check::<Arm946EsThumb>(pc, &bytes, i);
            } else {
                assert!(
                    Arm946EsThumb::decode_one(&bytes, &pc).is_err(),
                    "v5TE {word:04x} at {pc:x}"
                );
            }
        }
    }
}

#[test]
fn thumb_branch_pairs() {
    for n in -1024i16..1024 {
        for lo in [0u16, 1, 0x12a, 0x7fe, 0x7ff] {
            let hi = (0xf000 | (n as u16 & 0x7ff)).to_le_bytes();
            let disp = i32::from(n) * 4096 + i32::from(lo) * 2;
            let bl = [hi[0], hi[1], lo as u8, 0xf8 | (lo >> 8) as u8];
            let insn = T::BranchLink { displacement: disp };
            check::<Arm7TdmiThumb>(PC, &bl, insn);
            check::<Arm946EsThumb>(PC, &bl, T5::Armv4T(insn));
            if lo % 2 == 0 {
                check::<Arm946EsThumb>(
                    PC,
                    &[hi[0], hi[1], lo as u8, 0xe8 | (lo >> 8) as u8],
                    T5::BranchLinkExchangeImmediate { displacement: disp },
                );
            }
        }
    }
}

fn arm(word: u32, insn: A) {
    check::<Arm7TdmiArm>(PC, &word.to_le_bytes(), insn);
    check::<Arm946EsArm>(PC, &word.to_le_bytes(), A5::Armv4T(insn));
}

#[test]
fn arm_alu_shifts_and_multiply() {
    use ImmediateShift as Sh;
    use Op::*;
    let ops = [
        And,
        ExclusiveOr,
        Subtract,
        ReverseSubtract,
        Add,
        AddWithCarry,
        SubtractWithCarry,
        ReverseSubtractWithCarry,
        Test,
        TestEquivalence,
        Compare,
        CompareNegative,
        Or,
        Move,
        BitClear,
        MoveNot,
    ];
    for (c, condition) in (0u32..).zip(CONDITIONS) {
        for (opcode, operation) in (0u32..).zip(ops) {
            let compare = matches!(
                operation,
                Test | TestEquivalence | Compare | CompareNegative
            );
            let n = if matches!(operation, Move | MoveNot) {
                0
            } else {
                3
            };
            let d = if compare { 0 } else { 7 };
            for set_flags in [false, true] {
                if compare && !set_flags {
                    continue;
                }
                let fields =
                    c << 28 | opcode << 21 | u32::from(set_flags) << 20 | n << 16 | d << 12 | 10;
                let data = |bits, second| {
                    arm(
                        fields | bits,
                        A::DataProcessing {
                            condition,
                            operation,
                            set_flags,
                            destination: reg(d as u16),
                            first: reg(n as u16),
                            second,
                        },
                    )
                };
                for (s, kind) in (0..).zip([
                    Shift::LogicalLeft,
                    Shift::LogicalRight,
                    Shift::ArithmeticRight,
                    Shift::RotateRight,
                ]) {
                    data(
                        5 << 8 | s << 5 | 0x10,
                        Operand2::RegisterShift {
                            register: reg(10),
                            kind,
                            amount: reg(5),
                        },
                    );
                }
                for a in 0u8..32 {
                    let count = if a == 0 { 32 } else { a };
                    let shifts = [
                        Sh::LogicalLeft(a),
                        Sh::LogicalRight(count),
                        Sh::ArithmeticRight(count),
                        if a == 0 {
                            Sh::RotateRightExtended
                        } else {
                            Sh::RotateRight(a)
                        },
                    ];
                    for (s, shift) in (0..).zip(shifts) {
                        data(
                            u32::from(a) << 7 | s << 5,
                            Operand2::Register {
                                register: reg(10),
                                shift,
                            },
                        );
                    }
                }
            }
        }
        for accumulate in [false, true] {
            for set_flags in [false, true] {
                // Rd=7, Rn=2 (only MLA), Rs=5, Rm=10. RdHi=7 and RdLo=2 for long products.
                let base = c << 28
                    | u32::from(accumulate) << 21
                    | u32::from(set_flags) << 20
                    | 0x0007_059a;
                let addend = if accumulate { 2 } else { 0 };
                arm(
                    base | addend << 12,
                    A::Multiply {
                        condition,
                        accumulate,
                        set_flags,
                        destination: reg(7),
                        multiplicand: reg(10),
                        multiplier: reg(5),
                        addend: reg(addend as u16),
                    },
                );
                for signed in [false, true] {
                    arm(
                        base | 0x0080_2000 | u32::from(signed) << 22,
                        A::MultiplyLong {
                            condition,
                            signed,
                            accumulate,
                            set_flags,
                            destination_low: reg(2),
                            destination_high: reg(7),
                            multiplicand: reg(10),
                            multiplier: reg(5),
                        },
                    );
                }
            }
        }
    }
}

#[test]
fn armv5te_saturation_and_halfword_selection() {
    use SaturatingOperation::*;
    for (c, condition) in (0u32..).zip(CONDITIONS) {
        let pair =
            |bits: u32, insn| check::<Arm946EsArm>(PC, &(c << 28 | bits).to_le_bytes(), insn);
        for (op, operation) in (0..).zip([Add, Subtract, DoubleAndAdd, DoubleAndSubtract]) {
            // QSUB Rd,Rm,Rn subtracts Rn (bits 19:16) from Rm (bits 3:0).
            pair(
                0x0105_705a | op << 21,
                A5::SaturatingArithmetic {
                    condition,
                    operation,
                    destination: reg(7),
                    first: reg(10),
                    second: reg(5),
                },
            );
        }
        pair(
            0x016f_7f1a,
            A5::CountLeadingZeros {
                condition,
                destination: reg(7),
                source: reg(10),
            },
        );
        for (y, second_half) in [(0, Bottom), (0x40, Top)] {
            pair(
                0x0127_258a | y,
                A5::SignedWordHalfwordMultiplyAccumulate {
                    condition,
                    destination: reg(7),
                    word: reg(10),
                    halfword: reg(5),
                    half: second_half,
                    addend: reg(2),
                },
            );
            pair(
                0x0127_05aa | y,
                A5::SignedWordHalfwordMultiply {
                    condition,
                    destination: reg(7),
                    word: reg(10),
                    halfword: reg(5),
                    half: second_half,
                },
            );
            for (x, first_half) in [(0, Bottom), (0x20, Top)] {
                let first = reg(10);
                let second = reg(5);
                pair(
                    0x0107_258a | x | y,
                    A5::SignedHalfwordMultiplyAccumulate {
                        condition,
                        destination: reg(7),
                        first,
                        first_half,
                        second,
                        second_half,
                        addend: reg(2),
                    },
                );
                pair(
                    0x0147_258a | x | y,
                    A5::SignedHalfwordMultiplyAccumulateLong {
                        condition,
                        destination_low: reg(2),
                        destination_high: reg(7),
                        first,
                        first_half,
                        second,
                        second_half,
                    },
                );
                pair(
                    0x0167_058a | x | y,
                    A5::SignedHalfwordMultiply {
                        condition,
                        destination: reg(7),
                        first,
                        first_half,
                        second,
                        second_half,
                    },
                );
            }
        }
    }
}

// DDI 0100I, A5.2 (single transfer), A5.3 (extra transfers). The
// immediate flag has opposite polarity in the two addressing modes.
#[test]
fn arm_transfer_offsets_and_load_bits() {
    use arm7tdmi::{
        AddressOffset, AddressingMode2, AddressingMode3, HalfwordOffset, HalfwordTransferKind::*,
        IndexMode::*, TransferWidth::*,
    };
    for (p_w, index) in [
        (0, PostIndexed),
        (0x0020_0000, PostIndexedUser),
        (0x0100_0000, Offset),
        (0x0120_0000, PreIndexed),
    ] {
        for (u, add) in [(0, false), (0x0080_0000, true)] {
            for (c, condition) in (0u32..).zip(CONDITIONS) {
                let fields = c << 28 | p_w | u | 3 << 16 | 6 << 12;
                let base = reg(3);
                let register = reg(6);
                for (op, width, load) in [
                    (0x0400_0000, Word, false),
                    (0x0410_0000, Word, true),
                    (0x0440_0000, Byte, false),
                    (0x0450_0000, Byte, true),
                ] {
                    let single = |bits, offset| {
                        arm(
                            fields | op | bits,
                            A::SingleTransfer {
                                condition,
                                load,
                                width,
                                register,
                                address: AddressingMode2 {
                                    base,
                                    offset,
                                    add,
                                    index,
                                },
                            },
                        )
                    };
                    for i in [0, 1, 0xa53, 0xfff] {
                        single(i, AddressOffset::Immediate(i as u16));
                    }
                    use ImmediateShift::*;
                    for (shift_field, shift) in [
                        (0, LogicalLeft(0)),
                        (1, LogicalRight(32)),
                        (2, ArithmeticRight(32)),
                        (3, RotateRightExtended),
                        (4, LogicalLeft(1)),
                        (0x3d, LogicalRight(15)),
                        (0x42, ArithmeticRight(16)),
                        (0x7f, RotateRight(31)),
                    ] {
                        single(
                            0x0200_000a | shift_field << 5,
                            AddressOffset::Register {
                                register: reg(10),
                                shift,
                            },
                        );
                    }
                }
                if index == PostIndexedUser {
                    continue;
                }
                let extra = |bits: u32, offset| {
                    let address = AddressingMode3 {
                        base,
                        offset,
                        add,
                        index,
                    };
                    for (op, kind, load) in [
                        (0x0000_00b0, UnsignedHalfword, false),
                        (0x0010_00b0, UnsignedHalfword, true),
                        (0x0010_00d0, SignedByte, true),
                        (0x0010_00f0, SignedHalfword, true),
                    ] {
                        arm(
                            fields | bits | op,
                            A::HalfwordTransfer {
                                condition,
                                load,
                                kind,
                                register,
                                address,
                            },
                        );
                    }
                    // LDRD and STRD both have bit 20 clear. Bit 5 distinguishes them.
                    for (op, load) in [(0xd0, true), (0xf0, false)] {
                        check::<Arm946EsArm>(
                            PC,
                            &(fields | bits | op).to_le_bytes(),
                            A5::DoublewordTransfer {
                                condition,
                                load,
                                first_register: register,
                                address,
                            },
                        );
                    }
                };
                extra(10, HalfwordOffset::Register(reg(10)));
                for imm in 0..256u32 {
                    extra(
                        0x0040_0000 | (imm / 16) << 8 | (imm % 16),
                        HalfwordOffset::Immediate(imm as u8),
                    );
                }
            }
        }
    }
}

#[test]
fn arm_block_modes_and_swap_fields() {
    use arm7tdmi::{BlockAddressing::*, RegisterList, TransferWidth::*};
    for (op, width) in [(0xe103_709a, Word), (0xe143_709a, Byte)] {
        arm(
            op,
            A::Swap {
                condition: C::Always,
                width,
                destination: reg(7),
                source: reg(10),
                base: reg(3),
            },
        );
    }
    for (op, addressing) in [
        (0xe800_0000, DecrementAfter),
        (0xe880_0000, IncrementAfter),
        (0xe900_0000, DecrementBefore),
        (0xe980_0000, IncrementBefore),
    ] {
        // r3 outside the list, no PC, no user-bank writeback.
        for (s_w, user_registers, write_back) in [
            (0, false, false),
            (0x0020_0000, false, true),
            (0x0040_0000, true, false),
        ] {
            for (l, load) in [(0, false), (0x0010_0000, true)] {
                for bits in [1, 0x4000, 0x12a5, 0x7ff7] {
                    arm(
                        op | s_w | l | 3 << 16 | bits,
                        A::BlockTransfer {
                            condition: C::Always,
                            load,
                            addressing,
                            write_back,
                            user_registers,
                            base: reg(3),
                            registers: RegisterList::new(bits as u16).unwrap(),
                        },
                    );
                }
            }
        }
    }
}

mod system;
