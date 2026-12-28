//! CPU900H-45 and -169. Lowercase r comes from the prefix. The
//! destination width of a multiply need not be the prefix width.
use super::*;
use tlcs900h::{
    RegisterEncoding::{self, Current, Extended},
    RegisterInstruction as R, RegisterOperation, Step,
};

use super::ldc;

fn pair(size: OperandSize, r: RegisterEncoding) -> bool {
    match (size, r) {
        (Byte, Current(c)) => matches!(c.index(), 1 | 3 | 5 | 7),
        (Word, Current(_)) => true,
        (Byte, Extended(c)) => c.code() % 2 == 0,
        (Word, Extended(c)) => c.code() % 4 == 0,
        (Long, _) => false,
    }
}

fn operation(
    op: u8,
    size: OperandSize,
    r: RegisterEncoding,
    tail: u32,
) -> Option<(R, usize, bool)> {
    let (value, len) = match size {
        Byte => (tail & 255, 1),
        Word => (tail & 65535, 2),
        Long => (tail, 4),
    };
    let b = tail as u8;
    let w = tail as u16;
    let low = op & 7;
    let other = reg(low);
    let bw = size != Long;
    Some(match op {
        3 => (R::LoadImmediate(value), len, true),
        4 => (R::Push, 0, true),
        5 => (R::Pop, 0, true),
        6 => (R::Complement, 0, bw),
        7 => (R::Negate, 0, bw),
        8 | 9 => (
            R::MultiplyImmediate {
                signed: op == 9,
                value,
            },
            len,
            pair(size, r),
        ),
        10 | 11 => (
            R::DivideImmediate {
                signed: op == 11,
                value,
            },
            len,
            pair(size, r),
        ),
        12 => (R::Link(w as i16), 2, size == Long),
        13 => (R::Unlink, 0, size == Long),
        14 => (R::BitSearchForward, 0, size == Word),
        15 => (R::BitSearchBackward, 0, size == Word),
        0x10 => (R::DecimalAdjust, 0, size == Byte),
        0x12 => (R::ExtendZero, 0, size != Byte),
        0x13 => (R::ExtendSign, 0, size != Byte),
        0x14 => (R::PointerAdjust, 0, size != Byte),
        0x16 => (R::Mirror, 0, size == Word),
        0x19 => (R::MultiplyAccumulate, 0, size == Word && pair(size, r)),
        0x1c => (R::DecrementJump(b as i8), 1, bw),
        0x20..=0x24 => (
            R::CarryImmediate {
                operation: BITS[low as usize],
                bit: b,
            },
            1,
            bw && b < 16,
        ),
        0x28..=0x2c => (R::CarryAccumulator(BITS[low as usize]), 0, bw),
        0x2e => (R::LoadControl { control_code: b }, 1, ldc::control(size, b)),
        0x2f => (
            R::StoreControl { control_code: b },
            1,
            ldc::control(size, b),
        ),
        0x30..=0x34 => {
            let op = [6, 7, 8, 9, 5][low as usize];
            (
                R::BitImmediate {
                    operation: BITS[op],
                    bit: b,
                },
                1,
                bw && b < 16,
            )
        }
        0x38..=0x3a | 0x3c..=0x3e => {
            let shift = op % 4;
            let step = [Step::One, Step::Two, Step::Four][shift as usize];
            let n = u32::from(w) + (1 << shift);
            let modulus = n as u16;
            let ins = if op < 0x3c {
                R::ModuloIncrement { step, modulus }
            } else {
                R::ModuloDecrement { step, modulus }
            };
            // An overflowing n can truncate to a different, admissible operand.
            if n > 65535 {
                return None;
            }
            (
                ins,
                2,
                size == Word && ((1 + shift)..=15).any(|k| (1 << k) == n),
            )
        }
        0x40..=0x4f => (
            R::MultiplyCurrent {
                signed: op >= 0x48,
                source: other,
            },
            0,
            pair(size, Current(other)),
        ),
        0x50..=0x5f => (
            R::DivideCurrent {
                signed: op >= 0x58,
                source: other,
            },
            0,
            pair(size, Current(other)),
        ),
        0x60..=0x67 => (R::Increment(count(low)), 0, true),
        0x68..=0x6f => (R::Decrement(count(low)), 0, true),
        0x70..=0x7f => (R::SetCondition(CC[op as usize - 0x70]), 0, bw),
        0x88..=0x8f => (R::LoadToCurrent(other), 0, true),
        0x98..=0x9f => (R::LoadFromCurrent(other), 0, true),
        0xa8..=0xaf => (R::LoadSmallImmediate(low), 0, true),
        0xb8..=0xbf => (R::ExchangeCurrent(other), 0, bw),
        0xc8..=0xcf => (
            R::ArithmeticImmediate {
                operation: ALU[low as usize],
                value,
            },
            len,
            true,
        ),
        0xd8..=0xdf => (R::CompareSmallImmediate(low), 0, bw),
        0xe8..=0xef => {
            // Encoded 00 is count 16. Encoded 10 is forbidden but
            // the typed count 16 is covered by 00.
            if b == 16 {
                return None;
            }
            let count = if b == 0 { 16 } else { b };
            (
                R::ShiftImmediate {
                    operation: SHIFT[low as usize],
                    count,
                },
                1,
                b < 16,
            )
        }
        0xf8..=0xff => (R::ShiftAccumulator(SHIFT[low as usize]), 0, true),
        0x80..=0xff if op & 8 == 0 => (
            R::ArithmeticCurrent {
                operation: ALU[(op as usize - 0x80) / 16],
                other,
            },
            0,
            true,
        ),
        _ => return None,
    })
}

pub(crate) fn registers(full: bool) {
    for (prefix, size, width) in [(0xc8, Byte, 1), (0xd8, Word, 2), (0xe8, Long, 4)] {
        for n in 0..264 {
            let code = n as u8;
            let mut bytes = [0xA5; 10];
            let (r, aligned, index) = if n < 256 {
                bytes[0] = prefix - 1;
                bytes[1] = code;
                (general(code, 1).map(Extended), code % width == 0, 2)
            } else {
                bytes[0] = prefix + code;
                (Some(Current(reg(code))), true, 1)
            };
            for op in 0..=255 {
                bytes[index] = op;
                let mut case = |tail: u32| {
                    bytes[index + 1..index + 5].copy_from_slice(&tail.to_le_bytes());
                    let expected = r.and_then(|register| {
                        let (instruction, len, ok) = operation(op, size, register, tail)?;
                        let i = I::Register(RegisterOperation {
                            size,
                            register,
                            instruction,
                        });
                        Some((i, index + 1 + len, aligned && ok))
                    });
                    verify(&bytes, expected);
                };
                let immediate = matches!(op,3|8..=11|0xc8..=0xcf);
                if (immediate && size == Byte)
                    || matches!(op,0x1c|0x20..=0x24|0x2e..=0x34|0xe8..=0xef)
                {
                    (0..256).for_each(case);
                } else if (immediate && size == Word) || matches!(op,12|0x38..=0x3a|0x3c..=0x3e) {
                    if full
                        && aligned
                        && r.is_some()
                        && (size == Word || (op == 12 && size == Long))
                    {
                        (0..65536).for_each(case);
                    } else {
                        [0, 1, 2, 4, 7, 14, 28, 0x7fff, 0x8000, 0x9635, 0xffff]
                            .into_iter()
                            .for_each(case);
                    }
                } else if immediate {
                    for bit in 0..32 {
                        case(1 << bit);
                        case(!(1 << bit));
                    }
                    case(0);
                    case(0x9f81_c724);
                    case(u32::MAX);
                } else {
                    case(0);
                }
            }
        }
    }
}
