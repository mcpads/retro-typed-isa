//! ARM DDI 0100E §§3.13, 4–5, 10. Enumerate all eight rows of the
//! ARM-state map, separating the 1111 extension column before decoding
//! ordinary condition fields. DDI 0100I A4–5 for pre-v6 operand limits.
//! At PC + 8 ≡ 4 mod 8 the doubleword literal check depends on bit 2.
use super::pair::{check, reject};
use arm7tdmi::{Arm7TdmiArm, ArmInstruction as A, Condition, Register};
use arm946e_s::{Arm946EsArm, ArmInstruction as B, ArmInstruction::Armv4T};
#[path = "arm_conditions.rs"]
pub(crate) mod conditions;
#[path = "arm_words/coprocessor.rs"]
mod coprocessor;
#[path = "arm_words/data.rs"]
mod data;
#[path = "arm_words/transfers.rs"]
mod transfers;
const PC: u32 = 0x0400_0004;

fn nibble(word: u32, shift: u32) -> u32 {
    (word >> shift) & 15
}

fn r(i: u32) -> Register {
    Register::new(i as u8).unwrap()
}

pub(crate) fn operations() -> [arm7tdmi::DataOperation; 16] {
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

fn shift(word: u32) -> arm7tdmi::ImmediateShift {
    use arm7tdmi::ImmediateShift::*;
    let amount = (word >> 7 & 31) as u8;
    match ((word >> 5) & 3, amount) {
        (0, n) => LogicalLeft(n),
        (1, 0) => LogicalRight(32),
        (1, n) => LogicalRight(n),
        (2, 0) => ArithmeticRight(32),
        (2, n) => ArithmeticRight(n),
        (_, 0) => RotateRightExtended,
        (_, n) => RotateRight(n),
    }
}

fn expected(word: u32) -> Option<B> {
    let condition = conditions::CONDITIONS.get((word >> 28) as usize).copied();
    match word >> 25 & 7 {
        0 | 1 => data::operation(word, condition?),
        2 | 3 => transfers::single(word, condition),
        4 => transfers::block(word, condition?),
        5 => {
            let field = word % (1 << 24);
            let displacement = 4 * (field as i32 - if field < 1 << 23 { 0 } else { 1 << 24 });
            let link = word & (1 << 24) != 0;
            Some(if let Some(condition) = condition {
                Armv4T(A::Branch {
                    condition,
                    link,
                    displacement,
                })
            } else {
                B::BranchLinkExchangeImmediate {
                    displacement: displacement + if link { 2 } else { 0 },
                }
            })
        }
        6 => coprocessor::memory_or_pair(word, condition),
        _ if word & (1 << 24) == 0 => coprocessor::operation(word, condition),
        _ => Some(Armv4T(A::SoftwareInterrupt {
            condition: condition?,
            comment: word % (1 << 24),
        })),
    }
}

fn verify(word: u32) {
    let bytes = word.to_le_bytes();
    let meaning = expected(word);
    if let Some(Armv4T(value)) = meaning {
        check::<Arm7TdmiArm>(PC, &bytes, value);
    } else {
        reject::<Arm7TdmiArm>(PC, &bytes);
    }
    if let Some(value) = meaning {
        check::<Arm946EsArm>(PC, &bytes, value);
    } else {
        reject::<Arm946EsArm>(PC, &bytes);
    }
}

pub(crate) fn group(row: u32, full: bool) {
    for c in 0..16 {
        for high in 0..8192 {
            let prefix = (c << 28) | (row << 25) | (high << 12);
            if full || high % 256 == 0xf0 {
                for low in 0..4096 {
                    verify(prefix | low);
                }
            } else {
                for low in [
                    0, 1, 4, 15, 16, 0x31, 0x52, 0x73, 0x88, 0x9f, 0xb4, 0xd8, 0xfe, 0xf10, 0xf3f,
                    0xfff,
                ] {
                    verify(prefix | low);
                }
            }
        }
    }
}
