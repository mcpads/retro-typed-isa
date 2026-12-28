//! PSPDEV VFPU encodings, conversion immediates and unary operation
//! sizes. For packed conversions the suffix specifies the source size.
use super::{
    O,
    Op::*,
    Row,
    Size::{self, *},
    control::control_register,
    p, v,
};

pub(super) fn convert(word: u32, size: Size, d: u32, s: u32) -> Option<Row> {
    let destination = v(d);
    let source = v(s);
    let hi = word >> 16;
    let one = |op| (op, Some(size), O::DestinationVector { destination });
    let two = |op| {
        (
            op,
            Some(size),
            O::TwoVectors {
                destination,
                source,
            },
        )
    };
    Some(match hi {
        0xd000 => two(Move),
        0xd001 => two(AbsoluteValue),
        0xd002 => two(Negate),
        0xd003 if s == 0 && matches!(size, Pair | Quad) => one(Identity),
        0xd004 => two(SaturateZeroOne),
        0xd005 => two(SaturateNegativeOneOne),
        0xd006 if s == 0 => one(Zero),
        0xd007 if s == 0 => one(One),
        0xd010..=0xd018 => two([
            Reciprocal,
            ReciprocalSquareRoot,
            Sine,
            Cosine,
            Exponential2,
            Logarithm2,
            SquareRoot,
            ArcSine,
            NegativeReciprocal,
        ][(hi % 16) as usize]),
        0xd01a => two(NegativeSine),
        0xd01c => two(ReciprocalExponential2),
        0xd020 if d == 0 && size == Single => {
            (RandomSeed, Some(Single), O::SourceVector { source })
        }
        0xd021 if s == 0 => one(RandomInteger),
        0xd022 if s == 0 => one(RandomFloat1),
        0xd023 if s == 0 => one(RandomFloat2),
        0xd032 if matches!(size, Pair | Quad) => two(FloatToHalf),
        0xd033 if matches!(size, Single | Pair) => two(HalfToFloat),
        0xd036 if size == Single => two(SignBitZero),
        0xd037 if size == Single => two(LeadingBit),
        0xd038 if size == Single => two(UnsignedColorToIntegerFloatScaled),
        0xd039 if size == Single => two(ConvertColorToInteger),
        0xd03a if matches!(size, Single | Pair) => two(UnsignedShortToInteger),
        0xd03b if matches!(size, Single | Pair) => two(ShortToInteger),
        0xd03c if size == Quad => two(IntegerToUnsignedColor),
        0xd03d if size == Quad => two(IntegerToColor),
        0xd03e if matches!(size, Pair | Quad) => two(IntegerToUnsignedShort),
        0xd03f if matches!(size, Pair | Quad) => two(IntegerToShort),
        0xd040 if size == Quad => two(Sort1),
        0xd041 if size == Quad => two(Sort2),
        0xd042 if matches!(size, Pair | Quad) => two(Butterfly1),
        0xd043 if size == Quad => two(Butterfly2),
        0xd044 => two(OneComplement),
        0xd045 if matches!(size, Single | Pair) => two(OneComplementScaled),
        0xd046 if size != Single => two(Sum),
        0xd047 if size != Single => two(Average),
        0xd048 if size == Quad => two(Sort3),
        0xd049 if size == Quad => two(Sort4),
        0xd04a => two(Sign),
        // VMFVC and VMTVC each reuse one vector-size bit as
        // the high bit of the eight-bit control selector.
        0xd050 if word & 128 == 0 => (
            MoveFromVfpuControl,
            None,
            O::ControlAndVector {
                control: control_register((word >> 8) as u8, false)?,
                vector: destination,
            },
        ),
        0xd051 if word & 0x8000 == 0 => (
            MoveToVfpuControl,
            None,
            O::ControlAndVector {
                control: control_register(word as u8, true)?,
                vector: source,
            },
        ),
        0xd059 if size == Quad => two(ConvertTo4444),
        0xd05a if size == Quad => two(ConvertTo5551),
        0xd05b if size == Quad => two(ConvertTo5650),
        0xd061..=0xd073 if s == 0 => (
            Constant,
            Some(size),
            O::Constant {
                destination,
                constant: p::VfpuConstant::new((hi % 32) as u8).unwrap(),
            },
        ),
        0xd200..=0xd29f => {
            let form = [
                FloatToIntegerNearest,
                FloatToIntegerTruncate,
                FloatToIntegerUp,
                FloatToIntegerDown,
                IntegerToFloat,
            ][((hi - 0xd200) / 32) as usize];
            (
                form,
                Some(size),
                O::ImmediateAndTwoVectors {
                    destination,
                    source,
                    immediate: p::Immediate5::new(hi % 32).unwrap(),
                },
            )
        }
        0xd2a0..=0xd2af => (
            if hi < 0xd2a8 {
                ConditionalMoveTrue
            } else {
                ConditionalMoveFalse
            },
            Some(size),
            O::ConditionalMove {
                destination,
                source,
                condition: p::VfpuConditionBit::new((hi % 8) as u8).unwrap(),
            },
        ),
        0xd300..=0xd3ff if size == Single => (
            WriteBreakNumber,
            Some(Single),
            O::Immediate8AndTwoVectors {
                destination,
                source,
                immediate: p::Immediate8::new(hi % 256).unwrap(),
            },
        ),
        _ => return None,
    })
}
