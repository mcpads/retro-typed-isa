//! Allegrex VFPU. The bit diagrams in https://pspdev.github.io/vfpu-docs/
//! provide a second source for the shared selectors. Treat the register
//! numbers as assembly operands. VMMUL VS has a separate wire spelling.
use super::check;
use allegrex::{
    Allegrex, GeneralRegister, Immediate5, Immediate8, Immediate16, Instruction, MatrixRegister,
    VectorRegister,
    VectorSize::{self, *},
    VfpuForm, VfpuInstruction, VfpuOperands as O,
    VfpuOperation::{self, *},
};

const PC: u32 = 0x0880_0000;
const SIZES: [(u32, VectorSize); 4] = [
    (0, Single),
    (0x0080, Pair),
    (0x8000, Triple),
    (0x8080, Quad),
];
fn v(i: u8) -> VectorRegister {
    VectorRegister::new(i).unwrap()
}
fn m(i: u8) -> MatrixRegister {
    MatrixRegister::new(i).unwrap()
}

#[track_caller]
fn pair(word: u32, operation: VfpuOperation, size: Option<VectorSize>, operands: O) {
    let form = VfpuForm::new(operation, size).unwrap_or_else(|| panic!("{operation:?} {size:?}"));
    assert_eq!((form.operation(), form.size()), (operation, size));
    let vf = VfpuInstruction::new(form, operands).unwrap();
    check::<Allegrex>(PC, &word.to_le_bytes(), Instruction::Vfpu(vf));
}

#[test]
fn conversions_and_predicates() {
    use allegrex::{VfpuCompareCondition::*, VfpuConditionBit, VfpuConstant};
    let flags = [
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
    ];
    for (sz, size) in SIZES {
        let (d, s, t) = (0x0b, 0x54, 0x25);
        let ds = sz | s << 8 | d;
        let destination = v(d as u8);
        let source = v(s as u8);
        for (opcode, op) in [
            (0xd200_0000, FloatToIntegerNearest),
            (0xd220_0000, FloatToIntegerTruncate),
            (0xd240_0000, FloatToIntegerUp),
            (0xd260_0000, FloatToIntegerDown),
            (0xd280_0000, IntegerToFloat),
            (0xf3a0_0000, Rotate),
        ] {
            if op == Rotate && size == Single {
                continue;
            }
            for n in 0..32 {
                pair(
                    opcode | n << 16 | ds,
                    op,
                    Some(size),
                    O::ImmediateAndTwoVectors {
                        destination,
                        source,
                        immediate: Immediate5::new(n).unwrap(),
                    },
                );
            }
        }
        for (bits, condition) in (0..).zip(flags) {
            pair(
                0x6c00_0000 | sz | t << 16 | s << 8 | bits,
                Compare,
                Some(size),
                O::Compare {
                    condition,
                    left: source,
                    right: v(t as u8),
                },
            );
        }
        for n in 0..=7 {
            for (opc, op) in [
                (0xd2a0_0000, ConditionalMoveTrue),
                (0xd2a8_0000, ConditionalMoveFalse),
            ] {
                pair(
                    opc | n << 16 | ds,
                    op,
                    Some(size),
                    O::ConditionalMove {
                        destination,
                        source,
                        condition: VfpuConditionBit::new(n as u8).unwrap(),
                    },
                );
            }
        }
        for n in 1..=19 {
            pair(
                0xd060_0000 | sz | n << 16 | d,
                Constant,
                Some(size),
                O::Constant {
                    destination,
                    constant: VfpuConstant::new(n as u8).unwrap(),
                },
            );
        }
    }
    for (base, op) in [
        (0xdf00_0000, IntegerImmediate),
        (0xdf80_0000, FloatImmediate),
    ] {
        pair(
            base | 0x0049_8c27,
            op,
            Some(Single),
            O::VectorImmediate16 {
                destination: v(0x49),
                immediate: Immediate16::new(0x8c27).unwrap(),
            },
        );
    }
    pair(
        0xd3b6_532a,
        WriteBreakNumber,
        Some(Single),
        O::Immediate8AndTwoVectors {
            destination: v(0x2a),
            source: v(0x53),
            immediate: Immediate8::new(0xb6).unwrap(),
        },
    );
}

#[test]
fn vector_and_matrix_operand_classes() {
    for (sz, size) in SIZES {
        // VD=8, VS=0x34 and VT=0x1c select three distinct blocks.
        let three = |base, op| {
            pair(
                base | sz | 0x001c_3408,
                op,
                Some(size),
                O::ThreeVectors {
                    destination: v(8),
                    left: v(0x34),
                    right: v(0x1c),
                },
            )
        };
        for (opcode, op) in [
            (0x6000_0000, Add),
            (0x6080_0000, Subtract),
            (0x6400_0000, Multiply),
            (0x6d00_0000, Minimum),
            (0x6d80_0000, Maximum),
            (0x6e80_0000, CompareThreeWay),
            (0x6f00_0000, SetGreaterThanOrEqual),
            (0x6f80_0000, SetLessThan),
        ] {
            three(opcode, op);
        }
        match size {
            Single => {
                three(0x6380_0000, Divide);
                three(0x6100_0000, ScaleByExponent);
            }
            Pair => three(0x6700_0000, Determinant),
            Triple => {
                three(0x6680_0000, CrossProduct);
                three(0xf280_0000, CrossProductQuaternion);
            }
            Quad => three(0xf280_0000, QuaternionMultiply),
        }
        if size != Single {
            three(0x6480_0000, DotProduct);
            three(0x6500_0000, Scale);
            three(0x6600_0000, HomogeneousDotProduct);
            pair(
                0xf21c_3408 | sz,
                MatrixScale,
                Some(size),
                O::MatrixScale {
                    destination: m(8),
                    source: m(0x34),
                    scale: v(0x1c),
                },
            );
            pair(
                0xf380_3408 | sz,
                MatrixMove,
                Some(size),
                O::TwoMatrices {
                    destination: m(8),
                    source: m(0x34),
                },
            );
            for (opcode, op) in [
                (0xf383_0000, MatrixIdentity),
                (0xf386_0000, MatrixZero),
                (0xf387_0000, MatrixOne),
            ] {
                pair(
                    opcode | sz | 8,
                    op,
                    Some(size),
                    O::DestinationMatrix { destination: m(8) },
                );
            }
        }
    }
    // Homogeneous transforms use a vector with one fewer component.
    for (opcode, op, size) in [
        (0xf080_0000, HomogeneousTransform2, Pair),
        (0xf080_0080, Transform2, Pair),
        (0xf100_0080, HomogeneousTransform3, Triple),
        (0xf100_8000, Transform3, Triple),
        (0xf180_8000, HomogeneousTransform4, Quad),
        (0xf180_8080, Transform4, Quad),
    ] {
        pair(
            opcode | 0x001c_3408,
            op,
            Some(size),
            O::MatrixVectorTransform {
                destination: v(8),
                matrix: m(0x34),
                vector: v(0x1c),
            },
        );
    }
}

// Sony VFPU pp. 211, 213, 215. Each entry pairs a matrix register in
// bank zero with the VS field for VMMUL. Use all eight banks.
#[test]
pub(crate) fn vmmul_submatrix_positions() {
    let pair_sources = &[
        (0, 0x20),
        (2, 0x60),
        (0x40, 0x22),
        (0x42, 0x62),
        (0x20, 0),
        (0x60, 2),
        (0x22, 0x40),
        (0x62, 0x42),
    ];
    let triple_sources = &[
        (0, 0x20),
        (1, 0x60),
        (0x40, 0x21),
        (0x41, 0x61),
        (0x20, 0),
        (0x60, 1),
        (0x21, 0x40),
        (0x61, 0x41),
    ];
    for (base, size, sources) in [
        (0xf000_0080, Pair, &pair_sources[..]),
        (0xf000_8000, Triple, &triple_sources[..]),
        (0xf000_8080, Quad, &[(0, 0x20), (0x20, 0)]),
    ] {
        for bank in 0..8u8 {
            let vd = (bank + 1) % 8 * 4;
            let vt = (bank + 2) % 8 * 4;
            for &(name, field) in sources {
                let left = m(bank * 4 + name);
                let vs = bank * 4 + field;
                let word = base | u32::from(vt) << 16 | u32::from(vs) << 8 | u32::from(vd);
                pair(
                    word,
                    MatrixMultiply,
                    Some(size),
                    O::ThreeMatrices {
                        destination: m(vd),
                        left,
                        right: m(vt),
                    },
                );
            }
        }
    }
}

#[test]
fn unary_and_destination_fields() {
    for (sz, size) in SIZES {
        let two = |base, op| {
            pair(
                base | sz | 0x240c,
                op,
                Some(size),
                O::TwoVectors {
                    destination: v(12),
                    source: v(36),
                },
            )
        };
        let one = |base, op| {
            pair(
                base | sz | 12,
                op,
                Some(size),
                O::DestinationVector { destination: v(12) },
            )
        };
        for (opcode, op) in [
            (0xd000_0000, Move),
            (0xd001_0000, AbsoluteValue),
            (0xd002_0000, Negate),
            (0xd004_0000, SaturateZeroOne),
            (0xd005_0000, SaturateNegativeOneOne),
            (0xd010_0000, Reciprocal),
            (0xd011_0000, ReciprocalSquareRoot),
            (0xd012_0000, Sine),
            (0xd013_0000, Cosine),
            (0xd014_0000, Exponential2),
            (0xd015_0000, Logarithm2),
            (0xd016_0000, SquareRoot),
            (0xd017_0000, ArcSine),
            (0xd018_0000, NegativeReciprocal),
            (0xd01a_0000, NegativeSine),
            (0xd01c_0000, ReciprocalExponential2),
            (0xd044_0000, OneComplement),
            (0xd04a_0000, Sign),
        ] {
            two(opcode, op);
        }
        for (opcode, op) in [
            (0xd006_0000, Zero),
            (0xd007_0000, One),
            (0xd021_0000, RandomInteger),
            (0xd022_0000, RandomFloat1),
            (0xd023_0000, RandomFloat2),
        ] {
            one(opcode, op);
        }
        if size == Single {
            two(0xd036_0000, SignBitZero);
            two(0xd037_0000, LeadingBit);
            two(0xd038_0000, UnsignedColorToIntegerFloatScaled);
            two(0xd039_0000, ConvertColorToInteger);
            pair(
                0xd020_2400,
                RandomSeed,
                Some(Single),
                O::SourceVector { source: v(36) },
            );
        } else {
            two(0xd046_0000, Sum);
            two(0xd047_0000, Average);
        }
        if matches!(size, Single | Pair) {
            two(0xd033_0000, HalfToFloat);
            two(0xd03a_0000, UnsignedShortToInteger);
            two(0xd03b_0000, ShortToInteger);
            two(0xd045_0000, OneComplementScaled);
        }
        if matches!(size, Pair | Quad) {
            one(0xd003_0000, Identity);
            two(0xd032_0000, FloatToHalf);
            two(0xd03e_0000, IntegerToUnsignedShort);
            two(0xd03f_0000, IntegerToShort);
            two(0xd042_0000, Butterfly1);
        }
        if size == Quad {
            for (opcode, op) in [
                (0xd03c_0000, IntegerToUnsignedColor),
                (0xd03d_0000, IntegerToColor),
                (0xd040_0000, Sort1),
                (0xd041_0000, Sort2),
                (0xd043_0000, Butterfly2),
                (0xd048_0000, Sort3),
                (0xd049_0000, Sort4),
                (0xd059_0000, ConvertTo4444),
                (0xd05a_0000, ConvertTo5551),
                (0xd05b_0000, ConvertTo5650),
            ] {
                two(opcode, op);
            }
        }
    }
}

#[test]
fn vector_memory_split_register_and_direction() {
    use allegrex::VfpuMemoryOffset;
    for (op, code, size, count) in [
        (Load, 0xc800_0000, Single, 128),
        (Store, 0xe800_0000, Single, 128),
        (Load, 0xd800_0000, Quad, 64),
        (Store, 0xf800_0000, Quad, 64),
        (StoreWriteBuffer, 0xf800_0002, Quad, 64),
        (StoreLeft, 0xf400_0000, Quad, 64),
        (StoreRight, 0xf400_0002, Quad, 64),
    ] {
        for index in 0u32..count {
            for disp in [i16::MIN, -4, 0, 0x128, 0x7ffc] {
                let word =
                    code | 11 << 21 | (index % 32) << 16 | u32::from(disp as u16) | (index >> 5);
                pair(
                    word,
                    op,
                    Some(size),
                    O::MemoryVector {
                        vector: v(index as u8),
                        base: GeneralRegister::new(11).unwrap(),
                        offset: VfpuMemoryOffset::new(disp).unwrap(),
                    },
                );
            }
        }
    }
}

#[test]
fn branches_and_control_direction() {
    use allegrex::{VfpuConditionBit, VfpuControlRegister};
    for index in 0u32..8 {
        for (base, op) in [
            (0x4900_0000, BranchFalse),
            (0x4901_0000, BranchTrue),
            (0x4902_0000, BranchFalseLikely),
            (0x4903_0000, BranchTrueLikely),
        ] {
            pair(
                base | index << 18 | 0xfffd,
                op,
                None,
                O::Branch {
                    condition: VfpuConditionBit::new(index as u8).unwrap(),
                    target: PC + 4 - 12,
                },
            );
        }
    }
    let general = GeneralRegister::new(19).unwrap();
    let control = VfpuControlRegister::Condition;
    let vector = v(0x52);
    for (word, op) in [(0x4873_0052, MoveFromVector), (0x48f3_0052, MoveToVector)] {
        pair(word, op, None, O::GeneralAndVector { general, vector });
    }
    for (word, op) in [(0x4873_0083, MoveFromControl), (0x48f3_0083, MoveToControl)] {
        pair(word, op, None, O::GeneralAndControl { general, control });
    }
    for (word, op) in [
        (0xd050_8352, MoveFromVfpuControl),
        (0xd051_5283, MoveToVfpuControl),
    ] {
        pair(word, op, None, O::ControlAndVector { control, vector });
    }
    for (word, op) in [
        (0xffff_0000, NoOperation),
        (0xffff_040d, Flush),
        (0xffff_0320, Synchronize),
        (0x4860_00ff, SynchronizeCpu),
    ] {
        pair(word, op, None, O::None);
    }
}

#[test]
fn prefix_lanes() {
    use allegrex::{
        DestinationPrefixLane as Dst, DestinationSaturation as Sat, SourcePrefixConstant as K,
        SourcePrefixLane as Src, SourcePrefixValue as Input, VectorComponent::*,
    };
    // Swizzle W, Y, 2, 1/3. Absolute Y and the high constant bank
    // occupy bits 9 and 11. Constant Z,W, negate X,Z.
    for (base, op) in [(0xdc00_0000, SourcePrefix), (0xdd00_0000, TargetPrefix)] {
        pair(
            base | 0x0005_ca67,
            op,
            None,
            O::SourcePrefix {
                lanes: [
                    Src {
                        value: Input::Component {
                            component: W,
                            absolute: false,
                        },
                        negate: true,
                    },
                    Src {
                        value: Input::Component {
                            component: Y,
                            absolute: true,
                        },
                        negate: false,
                    },
                    Src {
                        value: Input::Constant(K::Two),
                        negate: true,
                    },
                    Src {
                        value: Input::Constant(K::OneThird),
                        negate: false,
                    },
                ],
            },
        );
    }
    pair(
        0xde00_0a4c,
        DestinationPrefix,
        None,
        O::DestinationPrefix {
            lanes: [
                Dst {
                    saturation: Sat::None,
                    mask: false,
                },
                Dst {
                    saturation: Sat::NegativeOneToOne,
                    mask: true,
                },
                Dst {
                    saturation: Sat::None,
                    mask: false,
                },
                Dst {
                    saturation: Sat::ZeroToOne,
                    mask: true,
                },
            ],
        },
    );
}
