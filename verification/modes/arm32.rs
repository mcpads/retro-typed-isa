//! ARM DDI 0100E §§4.1, 5 and DDI 0100I A3–A5. Pre-v6 operand
//! constraints apply even when the operation would be predicated off.
use super::{check, reject, unencodable};
use arm7tdmi::{Arm7TdmiArm as V4, ArmInstruction as A, Condition::Always, Register};
use arm946e_s::{Arm946EsArm as V5, ArmInstruction as B};
#[path = "../arm_conditions.rs"]
mod conditions;
use conditions::CONDITIONS;
mod banks;
mod multiply;
mod transfer;
const PC: u32 = 0x0400_0000;

fn reg(n: u32) -> Register {
    Register::new(n as u8).unwrap()
}

fn both(word: u32, i: A, admitted: bool) {
    let bytes = word.to_le_bytes();
    if admitted {
        check::<V4>(PC, &bytes, i);
        check::<V5>(PC, &bytes, B::Armv4T(i));
    } else {
        reject::<V4>(PC, &bytes);
        reject::<V5>(PC, &bytes);
        unencodable::<V4>(PC, i);
        unencodable::<V5>(PC, B::Armv4T(i));
    }
}

fn extension(word: u32, i: B, admitted: bool) {
    let bytes = word.to_le_bytes();
    reject::<V4>(PC, &bytes);
    if admitted {
        check::<V5>(PC, &bytes, i);
    } else {
        reject::<V5>(PC, &bytes);
        unencodable::<V5>(PC, i);
    }
}

fn operations() -> [arm7tdmi::DataOperation; 16] {
    use arm7tdmi::DataOperation::*;
    [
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
    ]
}

#[test]
fn rotated_immediates() {
    use arm7tdmi::{Operand2, RotatedImmediate};
    for field in 0u32..4096 {
        let distance = (field / 256) * 2;
        let literal = field & 255;
        let operand = RotatedImmediate::new(literal as u8, distance as u8).unwrap();
        // Duplicate the byte at bit 32 and select a 32-bit window.
        let repeated = u64::from(literal) * 0x1_0000_0001;
        assert_eq!(operand.resolved_value(), (repeated >> distance) as u32);
        for (c, condition) in (0u32..).zip(CONDITIONS) {
            for (opcode, operation) in (0u32..).zip(operations()) {
                let test = (8..=11).contains(&opcode);
                let rn = if matches!(opcode, 13 | 15) { 0 } else { 13 };
                let rd = if test { 0 } else { 12 };
                for set_flags in [false, true] {
                    // S=0 in the test rows enters a different opcode map (MSR etc.).
                    if test && !set_flags {
                        continue;
                    }
                    let word = c << 28
                        | 0x0200_0000
                        | opcode << 21
                        | u32::from(set_flags) << 20
                        | rn << 16
                        | rd << 12
                        | field;
                    both(
                        word,
                        A::DataProcessing {
                            condition,
                            operation,
                            set_flags,
                            first: reg(rn),
                            destination: reg(rd),
                            second: Operand2::Immediate(operand),
                        },
                        true,
                    );
                }
            }
        }
    }
}

#[test]
fn block_lists_and_writeback() {
    use arm7tdmi::{BlockAddressing::*, RegisterList};
    for (op, addressing) in [
        (0xe800_0000, DecrementAfter),
        (0xe880_0000, IncrementAfter),
        (0xe900_0000, DecrementBefore),
        (0xe980_0000, IncrementBefore),
    ] {
        for flags in 0..8 {
            let (s, w, l) = (flags & 4 != 0, flags & 2 != 0, flags & 1 != 0);
            for n in 0..16 {
                let word: u32 = op | flags << 20 | n << 16;
                reject::<V4>(PC, &word.to_le_bytes());
                reject::<V5>(PC, &word.to_le_bytes());
                for bits in 1..=u16::MAX {
                    let returning = s && l && bits >= 0x8000;
                    let contains_base = bits & (1 << n) != 0;
                    let has_earlier = bits & ((1 << n) - 1) != 0;
                    let allowed = n != 15
                        && (!s || returning || !w)
                        && (!w || !contains_base || (!l && !has_earlier));
                    let op = A::BlockTransfer {
                        condition: Always,
                        load: l,
                        addressing,
                        write_back: w,
                        user_registers: s,
                        base: reg(n),
                        registers: RegisterList::new(bits).unwrap(),
                    };
                    both(word | u32::from(bits), op, allowed);
                }
            }
        }
    }
}

#[test]
fn register_controlled_shifts() {
    use arm7tdmi::{Operand2, ShiftKind::*};
    for (opcode, operation) in (0u32..).zip(operations()) {
        let test = (8..=11).contains(&opcode);
        for set_flags in [false, true] {
            if test && !set_flags {
                continue;
            }
            for fields in 0u32..65536 {
                let (n, d, s, m) = (
                    fields >> 12,
                    (fields >> 8) & 15,
                    (fields >> 4) & 15,
                    fields & 15,
                );
                let allowed = n != 15
                    && d != 15
                    && s != 15
                    && m != 15
                    && (!test || d == 0)
                    && (!matches!(opcode, 13 | 15) || n == 0);
                let head = 0xe000_0010
                    | opcode << 21
                    | u32::from(set_flags) << 20
                    | n << 16
                    | d << 12
                    | s << 8
                    | m;
                for (code, kind) in
                    (0..).zip([LogicalLeft, LogicalRight, ArithmeticRight, RotateRight])
                {
                    both(
                        head | code << 5,
                        A::DataProcessing {
                            condition: Always,
                            operation,
                            set_flags,
                            first: reg(n),
                            destination: reg(d),
                            second: Operand2::RegisterShift {
                                register: reg(m),
                                kind,
                                amount: reg(s),
                            },
                        },
                        allowed,
                    );
                }
            }
        }
    }
}
