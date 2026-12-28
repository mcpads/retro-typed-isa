//! DDI 0100E Tables 3-4 and 3-5. Classify the extension spaces
//! before the ordinary data operations and their Operand2 forms.
use super::*;
use arm7tdmi::{
    Operand2, RotatedImmediate, ShiftKind::*, StatusMask, StatusRegister, StatusSource,
    TransferWidth::*,
};
use arm946e_s::{HalfwordSelection::*, SaturatingOperation::*};

fn rotated(word: u32) -> RotatedImmediate {
    RotatedImmediate::new(word as u8, (2 * nibble(word, 8)) as u8).unwrap()
}

pub(super) fn operation(word: u32, condition: Condition) -> Option<B> {
    let (n, d, s, m) = (
        nibble(word, 16),
        nibble(word, 12),
        nibble(word, 8),
        nibble(word, 0),
    );
    let reg = word & (1 << 25) == 0;
    let opcode = nibble(word, 21) as usize;
    let set_flags = word & (1 << 20) != 0;
    if reg && word & 0x90 == 0x90 {
        return if word & 0x60 == 0 {
            multiply_or_swap(word, condition)
        } else {
            transfers::extra(word, condition)
        };
    }
    if (8..=11).contains(&opcode) {
        if !set_flags {
            return control(word, condition);
        }
        if d != 0 {
            return None;
        }
    }
    if matches!(opcode, 13 | 15) && n != 0 {
        return None;
    }
    let second = if !reg {
        Operand2::Immediate(rotated(word))
    } else if word & 16 == 0 {
        Operand2::Register {
            register: r(m),
            shift: shift(word),
        }
    } else {
        if [n, d, s, m].contains(&15) {
            return None;
        }
        let kind =
            [LogicalLeft, LogicalRight, ArithmeticRight, RotateRight][(word >> 5 & 3) as usize];
        Operand2::RegisterShift {
            register: r(m),
            kind,
            amount: r(s),
        }
    };
    Some(Armv4T(A::DataProcessing {
        condition,
        operation: operations()[opcode],
        set_flags,
        first: r(n),
        destination: r(d),
        second,
    }))
}

fn multiply_or_swap(word: u32, condition: Condition) -> Option<B> {
    let (h, l, s, m) = (
        nibble(word, 16),
        nibble(word, 12),
        nibble(word, 8),
        nibble(word, 0),
    );
    if [h, l, s, m].contains(&15) || h == m {
        return None;
    }
    let accumulate = word & (1 << 21) != 0;
    let set_flags = word & (1 << 20) != 0;
    let multiplicand = r(m);
    let multiplier = r(s);
    Some(Armv4T(match word >> 20 & 31 {
        0..=3 if accumulate || l == 0 => A::Multiply {
            condition,
            accumulate,
            set_flags,
            destination: r(h),
            multiplicand,
            multiplier,
            addend: r(l),
        },
        8..=15 if h != l && l != m => A::MultiplyLong {
            condition,
            signed: word & (1 << 22) != 0,
            accumulate,
            set_flags,
            destination_low: r(l),
            destination_high: r(h),
            multiplicand,
            multiplier,
        },
        op @ (16 | 20) if s == 0 && h != l => A::Swap {
            condition,
            width: if op == 16 { Word } else { Byte },
            base: r(h),
            destination: r(l),
            source: r(m),
        },
        _ => return None,
    }))
}

fn control(word: u32, condition: Condition) -> Option<B> {
    let (n, d, s, m) = (
        nibble(word, 16),
        nibble(word, 12),
        nibble(word, 8),
        nibble(word, 0),
    );
    let selector = word >> 21 & 3;
    let status = if selector < 2 {
        StatusRegister::Current
    } else {
        StatusRegister::Saved
    };
    let sub = nibble(word, 4);
    let immediate = word & (1 << 25) != 0;
    if immediate || sub == 0 {
        return Some(Armv4T(match selector {
            0 | 2 if !immediate && n == 15 && d != 15 && word % 4096 == 0 => {
                A::MoveStatusToRegister {
                    condition,
                    source: status,
                    destination: r(d),
                }
            }
            1 | 3 if n != 0 && d == 15 => {
                let mask = StatusMask::new(n as u8).unwrap();
                let source = if immediate {
                    StatusSource::Immediate(rotated(word))
                } else if s == 0 && m != 15 {
                    StatusSource::Register(r(m))
                } else {
                    return None;
                };
                A::MoveToStatusRegister {
                    condition,
                    destination: status,
                    mask,
                    source,
                }
            }
            _ => return None,
        }));
    }
    Some(match (sub, selector) {
        (1, 1) if n == 15 && d == 15 && s == 15 => Armv4T(A::BranchExchange {
            condition,
            target: r(m),
        }),
        (1, 3) if n == 15 && d != 15 && s == 15 && m != 15 => B::CountLeadingZeros {
            condition,
            destination: r(d),
            source: r(m),
        },
        (3, 1) if n == 15 && d == 15 && s == 15 && m != 15 => B::BranchLinkExchangeRegister {
            condition,
            target: r(m),
        },
        (5, op) if s == 0 && ![n, d, m].contains(&15) => B::SaturatingArithmetic {
            condition,
            operation: [Add, Subtract, DoubleAndAdd, DoubleAndSubtract][op as usize],
            destination: r(d),
            first: r(m),
            second: r(n),
        },
        (7, 1) if condition == Condition::Always => B::Breakpoint {
            comment: ((n << 12) + (d << 8) + (s << 4) + m) as u16,
        },
        (8 | 10 | 12 | 14, _) if ![n, d, s, m].contains(&15) => {
            let destination = r(n);
            let addend = r(d);
            let (first, second) = (r(m), r(s));
            let first_half = if sub & 2 == 0 { Bottom } else { Top };
            let second_half = if sub & 4 == 0 { Bottom } else { Top };
            match selector {
                0 => B::SignedHalfwordMultiplyAccumulate {
                    condition,
                    destination,
                    first,
                    first_half,
                    second,
                    second_half,
                    addend,
                },
                1 if first_half == Bottom => B::SignedWordHalfwordMultiplyAccumulate {
                    condition,
                    destination,
                    word: first,
                    halfword: second,
                    half: second_half,
                    addend,
                },
                1 if d == 0 => B::SignedWordHalfwordMultiply {
                    condition,
                    destination,
                    word: first,
                    halfword: second,
                    half: second_half,
                },
                2 if n != d => B::SignedHalfwordMultiplyAccumulateLong {
                    condition,
                    destination_low: addend,
                    destination_high: destination,
                    first,
                    first_half,
                    second,
                    second_half,
                },
                3 if d == 0 => B::SignedHalfwordMultiply {
                    condition,
                    destination,
                    first,
                    first_half,
                    second,
                    second_half,
                },
                _ => return None,
            }
        }
        _ => return None,
    })
}
