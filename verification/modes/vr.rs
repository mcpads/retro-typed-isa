//! NEC VR4300 U10504, §7 (FGR/FPR), ch. 17 and instruction
//! diagrams. Cover all 26 bits after COP1, including the zero fields.
//! https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf
use super::{check, reject, unencodable};
use vr4300::{
    Coprocessor, CoprocessorBranchCondition as B,
    FixedFormat::{Longword, Word},
    FloatingBinaryOperation as Binary,
    FloatingFormat::{Double, Single},
    FloatingRegister as F, FloatingRounding as Round, FloatingUnaryOperation as Unary,
    FpuControlRegister as Control, GeneralRegister as G, Instruction as I,
    NumericFormat::{Fixed, Floating},
    Vr4300Fr0 as Paired, Vr4300Fr1 as Wide,
};
#[path = "../predicates/vr.rs"]
mod conditions;

const PC: u64 = 0x8000_0000;

// A valid row in FR=1 and whether it is also valid in FR=0.
// MFC1 and MTC1 address 32-bit FGRs. Only DMFC1 / DMTC1 require
// even selectors in paired mode. Neither rule applies to FCR31.
fn row(word: u32) -> Option<(I, bool)> {
    let fmt = (word >> 21) & 31;
    let t = ((word >> 16) & 31) as u8;
    let s = ((word >> 11) & 31) as u8;
    let d = ((word >> 6) & 31) as u8;
    let function = word & 63;
    if fmt == 8 && t < 4 {
        let target = PC + 4;
        let delta = 4 * i64::from(word as i16);
        return Some((
            I::CoprocessorBranch {
                coprocessor: Coprocessor::FloatingPoint,
                condition: if t & 1 == 0 { B::False } else { B::True },
                likely: t >= 2,
                target: target.checked_add_signed(delta).unwrap(),
            },
            true,
        ));
    }
    let fr = |n| F::new(n).unwrap();
    if fmt < 8 && word & 0x7ff == 0 {
        let cpu = G::new(t).unwrap();
        let doubleword = fmt & 1 == 1;
        let control = || match s {
            0 => Some(Control::ImplementationRevision),
            31 => Some(Control::ControlStatus),
            _ => None,
        };
        let op = match fmt {
            0 | 1 => I::MoveFromFpu {
                doubleword,
                destination: cpu,
                source: fr(s),
            },
            4 | 5 => I::MoveToFpu {
                doubleword,
                source: cpu,
                destination: fr(s),
            },
            2 => I::MoveControlFromFpu {
                destination: cpu,
                source: control()?,
            },
            6 => I::MoveControlToFpu {
                source: cpu,
                destination: control()?,
            },
            _ => return None,
        };
        return Some((op, !doubleword || s % 2 == 0));
    }
    let paired = (s | t | d) & 1 == 0;
    let destination = fr(d);
    let source = fr(s);
    let source_format = match fmt {
        16 => Floating(Single),
        17 => Floating(Double),
        20 => Fixed(Word),
        21 => Fixed(Longword),
        _ => return None,
    };
    if t == 0 && matches!(function, 32 | 33 | 36 | 37) {
        let destination_format = match function {
            32 => Floating(Single),
            33 => Floating(Double),
            36 => Fixed(Word),
            _ => Fixed(Longword),
        };
        if source_format == destination_format || (fmt >= 20 && function >= 36) {
            return None;
        }
        return Some((
            I::FloatingConvert {
                destination_format,
                source_format,
                destination,
                source,
            },
            paired,
        ));
    }
    let Floating(format) = source_format else {
        return None;
    };
    let op = match function {
        0..=3 => I::FloatingBinary {
            operation: [
                Binary::Add,
                Binary::Subtract,
                Binary::Multiply,
                Binary::Divide,
            ][function as usize],
            format,
            destination,
            left: source,
            right: fr(t),
        },
        4..=7 if t == 0 => I::FloatingUnary {
            operation: [
                Unary::SquareRoot,
                Unary::AbsoluteValue,
                Unary::Move,
                Unary::Negate,
            ][function as usize - 4],
            format,
            destination,
            source,
        },
        8..=15 if t == 0 => I::FloatingRoundToInteger {
            rounding: [
                Round::NearestEven,
                Round::TowardZero,
                Round::TowardPositiveInfinity,
                Round::TowardNegativeInfinity,
            ][function as usize % 4],
            source_format: format,
            destination_format: if function < 12 { Longword } else { Word },
            destination,
            source,
        },
        48..=63 if d == 0 => I::FloatingCompare {
            format,
            predicate: conditions::PREDICATES[function as usize - 48],
            left: source,
            right: fr(t),
        },
        _ => return None,
    };
    Some((op, paired))
}

#[test]
fn entire_cop1_in_both_fr_modes() {
    let (mut wide, mut paired) = (0, 0);
    for word in 0x4400_0000u32..0x4800_0000 {
        let bytes = word.to_be_bytes();
        if let Some((i, even)) = row(word) {
            wide += 1;
            check::<Wide>(PC, &bytes, i);
            if even {
                paired += 1;
                check::<Paired>(PC, &bytes, i);
            } else {
                reject::<Paired>(PC, &bytes);
                unencodable::<Paired>(PC, i);
            }
        } else {
            reject::<Wide>(PC, &bytes);
            reject::<Paired>(PC, &bytes);
        }
    }
    // Four transfers, two control transfers, four branches, eight
    // binary operations, and 66 two-register forms (including compares).
    assert_eq!(
        wide,
        4 * 32 * 32 + 2 * 2 * 32 + 4 * 65536 + 8 * 32 * 32 * 32 + 66 * 32 * 32
    );
    assert_eq!(
        paired,
        2 * 32 * (32 + 16) + 2 * 2 * 32 + 4 * 65536 + 8 * 16 * 16 * 16 + 66 * 16 * 16
    );
}
