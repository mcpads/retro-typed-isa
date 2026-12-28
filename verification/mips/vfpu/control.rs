//! PSPDEV prefix lane tables, control selectors and the split VT field.
use super::{O, Op::*, Row, Size::*, g, p, relative, v};

pub(super) fn control_register(n: u8, write: bool) -> Option<p::VfpuControlRegister> {
    use p::VfpuControlRegister as R;
    Some(match n {
        128 => R::SourcePrefix,
        129 => R::TargetPrefix,
        130 => R::DestinationPrefix,
        131 => R::Condition,
        132 => R::InternalInformation4,
        135 if !write => R::Revision,
        136 => R::RandomState0,
        137 => R::RandomState1,
        138 => R::RandomState2,
        139 => R::RandomState3,
        140 => R::RandomState4,
        141 => R::RandomState5,
        142 => R::RandomState6,
        143 => R::RandomState7,
        _ => return None,
    })
}

pub(super) fn cop2(word: u32) -> Option<Row> {
    let rt = word >> 16 & 31;
    let index = word as u8;
    let general = g(rt);
    let write = (word >> 21) & 4 != 0;
    let (op, operands) = match (word >> 21) % 32 {
        8 => (
            [BranchFalse, BranchTrue, BranchFalseLikely, BranchTrueLikely][(rt % 4) as usize],
            O::Branch {
                condition: p::VfpuConditionBit::new((rt / 4) as u8).unwrap(),
                target: relative(word as u16),
            },
        ),
        3 if word == 0x4860_00ff => (SynchronizeCpu, O::None),
        3 | 7 if word & 0xff00 == 0 && index < 128 => (
            if write { MoveToVector } else { MoveFromVector },
            O::GeneralAndVector {
                general,
                vector: v(index.into()),
            },
        ),
        3 | 7 if word & 0xff00 == 0 => (
            if write {
                MoveToControl
            } else {
                MoveFromControl
            },
            O::GeneralAndControl {
                general,
                control: control_register(index, write)?,
            },
        ),
        _ => return None,
    };
    Some((op, None, operands))
}

pub(super) fn memory(word: u32) -> Option<Row> {
    let b = word & 2 != 0;
    let (op, size) = match word >> 26 {
        50 => (Load, Single),
        58 => (Store, Single),
        54 if !b => (Load, Quad),
        61 => (if b { StoreRight } else { StoreLeft }, Quad),
        62 => (if b { StoreWriteBuffer } else { Store }, Quad),
        _ => return None,
    };
    let upper = if size == Single { word % 4 } else { word % 2 };
    let vector = v(upper * 32 + (word >> 16) % 32);
    let offset = p::VfpuMemoryOffset::new((word as i16 >> 2) * 4).unwrap();
    let base = g((word >> 21) % 32);
    Some((
        op,
        Some(size),
        O::MemoryVector {
            vector,
            base,
            offset,
        },
    ))
}

fn source(word: u32, i: usize) -> p::SourcePrefixLane {
    use p::SourcePrefixConstant::*;
    use p::SourcePrefixValue::{Component, Constant};
    use p::VectorComponent::{W, X, Y, Z};
    let selector = ((word >> (2 * i)) % 4) as usize;
    let high = word & (1 << (8 + i)) != 0;
    let value = if word & (1 << (12 + i)) == 0 {
        Component {
            component: [X, Y, Z, W][selector],
            absolute: high,
        }
    } else {
        Constant(
            if high {
                [Three, OneThird, OneQuarter, OneSixth]
            } else {
                [Zero, One, Two, OneHalf]
            }[selector],
        )
    };
    p::SourcePrefixLane {
        value,
        negate: word & (1 << (16 + i)) != 0,
    }
}

fn destination(word: u32, i: u32) -> Option<p::DestinationPrefixLane> {
    use p::DestinationSaturation as S;
    let saturation = match (word >> (2 * i)) % 4 {
        0 => S::None,
        1 => S::ZeroToOne,
        3 => S::NegativeOneToOne,
        _ => return None,
    };
    Some(p::DestinationPrefixLane {
        saturation,
        mask: word & (1 << (8 + i)) != 0,
    })
}

pub(super) fn prefix_or_literal(word: u32) -> Option<Row> {
    Some(match word >> 24 {
        0xdc | 0xdd if (word >> 20) % 16 == 0 => (
            if word >> 24 == 0xdc {
                SourcePrefix
            } else {
                TargetPrefix
            },
            None,
            O::SourcePrefix {
                lanes: std::array::from_fn(|i| source(word, i)),
            },
        ),
        0xde if (word >> 12) % 4096 == 0 => (
            DestinationPrefix,
            None,
            O::DestinationPrefix {
                lanes: [
                    destination(word, 0)?,
                    destination(word, 1)?,
                    destination(word, 2)?,
                    destination(word, 3)?,
                ],
            },
        ),
        0xdf => (
            if word & (1 << 23) == 0 {
                IntegerImmediate
            } else {
                FloatImmediate
            },
            Some(Single),
            O::VectorImmediate16 {
                destination: v((word >> 16) % 128),
                immediate: p::Immediate16::new(word % 65536).unwrap(),
            },
        ),
        _ => return None,
    })
}
