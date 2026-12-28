//! VFPU forms in the PSP Hardware Manual profile. Cross-check the
//! variable fields with the PSPDEV diagrams and YAPSPD §§4.5, 4.9.
//! Preserve encodable register names even for noncanonical views.
//! The physical register file has a separate comparison.
use super::{PC, check, primary, relative};
use allegrex::{
    self as p, Allegrex,
    VectorSize::{self as Size, *},
    VfpuOperands as O,
    VfpuOperation::{self as Op, *},
};
use typed_isa_core::TypedIsa;

#[path = "vfpu/control.rs"]
mod control;
#[path = "vfpu/special.rs"]
mod special;

type Row = (Op, Option<Size>, O);

fn v(n: u32) -> p::VectorRegister {
    p::VectorRegister::new(n as u8).unwrap()
}
fn m(n: u32) -> p::MatrixRegister {
    p::MatrixRegister::new(n as u8).unwrap()
}
fn g(n: u32) -> p::GeneralRegister {
    p::GeneralRegister::new(n as u8).unwrap()
}

fn matrix(word: u32, size: Size, d: u32, s: u32, t: u32) -> Option<Row> {
    let op = (word >> 23) % 8;
    let dest = m(d);
    let source = m(s);
    let unsized_op = (word >> 16) as u16;
    let row = match (op, size) {
        (0, Pair | Triple | Quad) => {
            // Sony VFPU pp. 211, 213, 215. Read the operand name
            // directly from the word using FSL and the IDX bits of VS.
            let idx = s % 4;
            let fsl = word >> 14 & 1;
            let bank = s / 4 % 8;
            let rxc = 1 - (s / 32 % 2);
            let position = if size == Triple {
                (idx % 2) * 64 + idx / 2 * 2 + fsl
            } else {
                (idx / 2) * 64 + 2 * fsl + idx % 2
            };
            let name = position + 32 * rxc + 4 * bank;
            (
                MatrixMultiply,
                Some(size),
                O::ThreeMatrices {
                    destination: dest,
                    left: m(name),
                    right: m(t),
                },
            )
        }
        (1..=3, _) => {
            // A homogeneous input omits its final coordinate. The
            // wire size refers to the input, the mnemonic to the output.
            let (operation, dimension) = match (op, size) {
                (1, Single) => (HomogeneousTransform2, Pair),
                (1, Pair) => (Transform2, Pair),
                (2, Pair) => (HomogeneousTransform3, Triple),
                (2, Triple) => (Transform3, Triple),
                (3, Triple) => (HomogeneousTransform4, Quad),
                (3, Quad) => (Transform4, Quad),
                _ => return None,
            };
            (
                operation,
                Some(dimension),
                O::MatrixVectorTransform {
                    destination: v(d),
                    matrix: source,
                    vector: v(t),
                },
            )
        }
        (4, Pair | Triple | Quad) => (
            MatrixScale,
            Some(size),
            O::MatrixScale {
                destination: dest,
                source,
                scale: v(t),
            },
        ),
        (5, Triple | Quad) => (
            if size == Triple {
                CrossProductQuaternion
            } else {
                QuaternionMultiply
            },
            Some(size),
            O::ThreeVectors {
                destination: v(d),
                left: v(s),
                right: v(t),
            },
        ),
        (7, Pair | Triple | Quad) => match unsized_op {
            0xf380 => (
                MatrixMove,
                Some(size),
                O::TwoMatrices {
                    destination: dest,
                    source,
                },
            ),
            0xf383 | 0xf386 | 0xf387 if s == 0 => {
                let form = match unsized_op {
                    0xf383 => MatrixIdentity,
                    0xf386 => MatrixZero,
                    _ => MatrixOne,
                };
                (form, Some(size), O::DestinationMatrix { destination: dest })
            }
            0xf3a0..=0xf3bf => (
                Rotate,
                Some(size),
                O::ImmediateAndTwoVectors {
                    destination: v(d),
                    source: v(s),
                    immediate: p::Immediate5::new(t % 32).unwrap(),
                },
            ),
            _ => return None,
        },
        _ => return None,
    };
    Some(row)
}

fn arithmetic(word: u32, size: Size, d: u32, s: u32, t: u32) -> Option<Row> {
    use p::VfpuCompareCondition::*;
    let left = v(s);
    let right = v(t);
    let form = match ((word >> 23) as u16, size) {
        (0xc0, _) => Add,
        (0xc1, _) => Subtract,
        (0xc2, Single) => ScaleByExponent,
        // The manual profile includes VDIV.S. PSPDEV also describes
        // other sizes, which are outside the declared instruction set.
        (0xc7, Single) => Divide,
        (0xc8, _) => Multiply,
        (0xc9, Pair | Triple | Quad) => DotProduct,
        (0xca, Pair | Triple | Quad) => Scale,
        (0xcc, Pair | Triple | Quad) => HomogeneousDotProduct,
        (0xcd, Triple) => CrossProduct,
        (0xce, Pair) => Determinant,
        (0xd8, _) if d < 16 => {
            let condition = [
                AlwaysFalse,
                Equal,
                LessThan,
                LessThanOrEqual,
                AlwaysTrue,
                NotEqual,
                GreaterThanOrEqual,
                GreaterThan,
                EqualZero,
                EqualNan,
                EqualInfinity,
                EqualInfinityOrNan,
                NotEqualZero,
                NotEqualNan,
                NotEqualInfinity,
                NotEqualInfinityAndNotNan,
            ][d as usize];
            return Some((
                Compare,
                Some(size),
                O::Compare {
                    condition,
                    left,
                    right,
                },
            ));
        }
        (0xda, _) => Minimum,
        (0xdb, _) => Maximum,
        (0xdd, _) => CompareThreeWay,
        (0xde, _) => SetGreaterThanOrEqual,
        (0xdf, _) => SetLessThan,
        _ => return None,
    };
    Some((
        form,
        Some(size),
        O::ThreeVectors {
            destination: v(d),
            left,
            right,
        },
    ))
}

fn expected(word: u32) -> Option<Row> {
    let d = word % 128;
    let s = (word >> 8) % 128;
    let t = (word >> 16) % 128;
    let size = match word & 0x8080 {
        0 => Single,
        0x80 => Pair,
        0x8000 => Triple,
        _ => Quad,
    };
    match word >> 26 {
        18 => control::cop2(word),
        24 | 25 | 27 => arithmetic(word, size, d, s, t),
        50 | 54 | 58 | 61 | 62 => control::memory(word),
        52 => special::convert(word, size, d, s),
        55 => control::prefix_or_literal(word),
        60 => matrix(word, size, d, s, t),
        63 => Some((
            match word {
                0xffff_0000 => NoOperation,
                0xffff_0320 => Synchronize,
                0xffff_040d => Flush,
                _ => return None,
            },
            None,
            O::None,
        )),
        _ => unreachable!(),
    }
}

fn verify(word: u32) {
    let bytes = word.to_le_bytes();
    if let Some((op, size, operands)) = expected(word) {
        let form =
            p::VfpuForm::new(op, size).unwrap_or_else(|| panic!("{word:08x}: {op:?} {size:?}"));
        let i = p::VfpuInstruction::new(form, operands).unwrap();
        check::<Allegrex>(PC, &bytes, p::Instruction::Vfpu(i));
    } else {
        let decoded = Allegrex::decode_one(&bytes, &PC);
        assert!(decoded.is_err(), "{word:08x}: {decoded:?}");
    }
}

pub(super) const PRIMARY: [u32; 13] = [18, 24, 25, 27, 50, 52, 54, 55, 58, 60, 61, 62, 63];

pub(crate) fn vfpu(full: bool) {
    for op in PRIMARY {
        if full || matches!(op, 18 | 52 | 55) {
            primary(op, true, |word, _, _, _| verify(word));
        } else if matches!(op, 24 | 25 | 27 | 60) {
            // Cover all VS,VT pairs in each size, sampling VD at
            // register boundaries. Include every VD for VMMUL.
            for upper in 0..(1 << 19) {
                let high = op << 26 | upper << 7;
                if high >> 23 == 0x1e0 {
                    for d in 0..128 {
                        verify(high | d);
                    }
                } else {
                    for d in [0, 15, 16, 31, 32, 63, 64, 127] {
                        verify(high | d);
                    }
                }
            }
        } else {
            primary(op, false, |word, _, _, _| verify(word));
            if op == 63 {
                for low in 0..=65535 {
                    verify(0xffff_0000 | low);
                }
            }
        }
    }
}
