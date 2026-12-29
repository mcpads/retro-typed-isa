//! COP1 register fields. VR4300 U10504EJ7V0UM00 Fig. 17-3, PSP FPU
//! Instruction Manual pp. 45, 49–52, 59, 63, EE Core Instruction Set
//! Manual 6.0 ch. 5 and 7 (COP1.S and COP1.W tables).
use super::check;

#[test]
pub(crate) fn vr4300_formats_and_rounding() {
    use vr4300::{
        FixedFormat::{Longword, Word},
        FloatingFormat::{Double, Single},
        FloatingRegister as F, FloatingRounding as R, Instruction as I,
        NumericFormat::{Fixed, Floating},
        Vr4300Fr0, Vr4300Fr1,
    };
    for fs in 0..32u32 {
        for fd in 0..32u32 {
            let source = F::new(fs as u8).unwrap();
            let destination = F::new(fd as u8).unwrap();
            let verify = |opcode: u32, ins: I| {
                let bytes = (opcode | fs << 11 | fd << 6).to_be_bytes();
                check::<Vr4300Fr1>(0x8000_0000, &bytes, ins);
                if (fs | fd) & 1 == 0 {
                    check::<Vr4300Fr0>(0x8000_0000, &bytes, ins);
                }
            };
            for (src, source_format) in [
                (16, Floating(Single)),
                (17, Floating(Double)),
                (20, Fixed(Word)),
                (21, Fixed(Longword)),
            ] {
                for (dst, destination_format) in [
                    (32, Floating(Single)),
                    (33, Floating(Double)),
                    (36, Fixed(Word)),
                    (37, Fixed(Longword)),
                ] {
                    if source_format == destination_format || (src >= 20 && dst >= 36) {
                        continue;
                    }
                    verify(
                        0x4400_0000 | src << 21 | dst,
                        I::FloatingConvert {
                            destination_format,
                            source_format,
                            destination,
                            source,
                        },
                    );
                }
            }
            for (format, source_format) in [(0x4600_0000, Single), (0x4620_0000, Double)] {
                for (base, destination_format) in [(8, Longword), (12, Word)] {
                    for (bits, rounding) in [
                        (0, R::NearestEven),
                        (1, R::TowardZero),
                        (2, R::TowardPositiveInfinity),
                        (3, R::TowardNegativeInfinity),
                    ] {
                        verify(
                            format | base | bits,
                            I::FloatingRoundToInteger {
                                rounding,
                                destination_format,
                                source_format,
                                destination,
                                source,
                            },
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn allegrex_conversions_and_rounding() {
    use allegrex::{
        Allegrex, FloatingRegister as F, FloatingRoundingOperation as R, Instruction as I,
    };
    for fs in 0..32u32 {
        for fd in 0..32u32 {
            let source = F::new(fs as u8).unwrap();
            let destination = F::new(fd as u8).unwrap();
            let fields = fs << 11 | fd << 6;
            for (op, ins) in [
                (
                    0x4680_0020,
                    I::ConvertWordToSingle {
                        source,
                        destination,
                    },
                ),
                (
                    0x4600_0024,
                    I::ConvertSingleToWord {
                        source,
                        destination,
                    },
                ),
            ] {
                check::<Allegrex>(0x0880_0000, &(op | fields).to_le_bytes(), ins);
            }
            for (fun, operation) in [
                (12, R::Round),
                (13, R::Truncate),
                (14, R::Ceiling),
                (15, R::Floor),
            ] {
                check::<Allegrex>(
                    0x0880_0000,
                    &(0x4600_0000 | fields | fun).to_le_bytes(),
                    I::FloatingRoundToWord {
                        operation,
                        source,
                        destination,
                    },
                );
            }
        }
    }
}

#[test]
fn ee_single_precision() {
    use super::ps2::ee;
    use r5900::{FloatingRegister as F, InstructionForm as I, Operands as O};
    for s in 0..32u32 {
        for d in 0..32u32 {
            let source = F::new(s as u8).unwrap();
            let destination = F::new(d as u8).unwrap();
            for (opcode, form) in [
                (0x4680_0020, I::CvtSW),
                (0x4600_0024, I::CvtWS),
                (0x4600_0005, I::AbsS),
                (0x4600_0006, I::MovS),
                (0x4600_0007, I::NegS),
            ] {
                ee(
                    opcode | s << 11 | d << 6,
                    form,
                    O::FloatingTwo {
                        source,
                        destination,
                    },
                );
            }
            // EE SQRT.S puts its only source in ft. The other unary
            // operations above put the source in fs.
            ee(
                0x4600_0004 | s << 16 | d << 6,
                I::SqrtS,
                O::FloatingTwo {
                    source,
                    destination,
                },
            );
            for (fun, form) in [
                (0x18, I::AddaS),
                (0x19, I::SubaS),
                (0x1a, I::MulaS),
                (0x1e, I::MaddaS),
                (0x1f, I::MsubaS),
            ] {
                ee(
                    0x4600_0000 | d << 16 | s << 11 | fun,
                    form,
                    O::FloatingAccumulatorPair {
                        left: source,
                        right: destination,
                    },
                );
            }
            for (fun, form) in [
                (0x30, I::CFS),
                (0x32, I::CEqS),
                (0x34, I::CLtS),
                (0x36, I::CLeS),
            ] {
                ee(
                    0x4600_0000 | d << 16 | s << 11 | fun,
                    form,
                    O::FloatingCompare {
                        left: source,
                        right: destination,
                    },
                );
            }
            for t in 0..32u32 {
                let right = F::new(t as u8).unwrap();
                for (fun, form) in [
                    (0, I::AddS),
                    (1, I::SubS),
                    (2, I::MulS),
                    (3, I::DivS),
                    (0x16, I::RsqrtS),
                    (0x1c, I::MaddS),
                    (0x1d, I::MsubS),
                    (0x28, I::MaxS),
                    (0x29, I::MinS),
                ] {
                    ee(
                        0x4600_0000 | t << 16 | s << 11 | d << 6 | fun,
                        form,
                        O::FloatingThree {
                            left: source,
                            right,
                            destination,
                        },
                    );
                }
            }
        }
    }
}

// Rows 6 and 7 of the two COP1 function tables. The enum names of
// C.NGLE and C.NGE differ between the profiles.
macro_rules! comparisons {
    ($predicate:ident, $ngle:ident, $nge:ident) => {{
        use $predicate::*;
        [
            (0x30, False),
            (0x31, Unordered),
            (0x32, Equal),
            (0x33, UnorderedOrEqual),
            (0x34, OrderedLessThan),
            (0x35, UnorderedOrLessThan),
            (0x36, OrderedLessThanOrEqual),
            (0x37, UnorderedOrLessThanOrEqual),
            (0x38, SignalingFalse),
            (0x39, $ngle),
            (0x3a, SignalingEqual),
            (0x3b, NotGreaterOrLess),
            (0x3c, LessThan),
            (0x3d, $nge),
            (0x3e, LessThanOrEqual),
            (0x3f, NotGreaterThan),
        ]
    }};
}

#[test]
fn vr4300_comparisons() {
    use vr4300::{
        FloatingComparePredicate as P, FloatingFormat::*, FloatingRegister as F, Instruction as I,
        Vr4300Fr0, Vr4300Fr1,
    };
    for fs in 0..32u32 {
        for ft in 0..32u32 {
            let left = F::new(fs as u8).unwrap();
            let right = F::new(ft as u8).unwrap();
            for (base, format) in [(0x4600_0000, Single), (0x4620_0000, Double)] {
                for (fun, predicate) in comparisons!(P, NotGreaterOrLessOrEqual, NotGreaterOrEqual)
                {
                    let bytes = (base | ft << 16 | fs << 11 | fun).to_be_bytes();
                    let ins = I::FloatingCompare {
                        format,
                        predicate,
                        left,
                        right,
                    };
                    check::<Vr4300Fr1>(0x8000_0000, &bytes, ins);
                    if (fs | ft) & 1 == 0 {
                        check::<Vr4300Fr0>(0x8000_0000, &bytes, ins);
                    }
                }
            }
        }
    }
}

#[test]
fn allegrex_comparisons() {
    use allegrex::{
        Allegrex, FloatingComparePredicate as P, FloatingRegister as F, Instruction as I,
    };
    for fs in 0..32u32 {
        for ft in 0..32u32 {
            let left = F::new(fs as u8).unwrap();
            let right = F::new(ft as u8).unwrap();
            for (fun, predicate) in comparisons!(P, NotGreaterLessOrEqual, NotGreaterThanOrEqual) {
                let bytes = (0x4600_0000 | ft << 16 | fs << 11 | fun).to_le_bytes();
                check::<Allegrex>(
                    0x0880_0000,
                    &bytes,
                    I::FloatingCompare {
                        predicate,
                        left,
                        right,
                    },
                );
            }
        }
    }
}
