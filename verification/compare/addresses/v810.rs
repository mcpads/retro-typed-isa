//! NEC U10082E formats III and IV. Never still owns the original field.
use super::{Rows, placed, sequential, split_fields, transfer};
use v810::{
    Condition as C, DecodeError, Instruction as Op, V810, decode_halfwords, encode_halfwords,
};

pub fn compare(rows: &mut Rows) {
    let conditions = [
        C::Overflow,
        C::CarryOrLower,
        C::ZeroOrEqual,
        C::NotHigher,
        C::Negative,
        C::Always,
        C::LessThan,
        C::LessOrEqual,
        C::NoOverflow,
        C::NoCarryOrNotLower,
        C::NotZeroOrNotEqual,
        C::Higher,
        C::Positive,
        C::Never,
        C::GreaterOrEqual,
        C::GreaterThan,
    ];
    for pc in [0, 2, 0xffff_fffc, 0xffff_fffe] {
        for (cc, condition) in conditions.into_iter().enumerate() {
            for i in 0..256 {
                let c = rows.read("v810_cc", pc, i);
                let first = u16::try_from(c.word).unwrap();
                assert_eq!(first, 0x8000 | ((cc as u16) << 9) | ((i as u16) << 1));
                assert_eq!(c.offset, i32::from(i as i8) * 2);
                let op = if condition == C::Never {
                    match std::num::NonZeroI8::new(i as i8) {
                        Some(halfwords) => Op::NopWithDisplacement { halfwords },
                        None => Op::Nop,
                    }
                } else {
                    Op::Branch {
                        condition,
                        displacement: c.offset.try_into().unwrap(),
                    }
                };
                let flow = placed::<V810>(&pc, &first.to_le_bytes(), op).control_flow;
                let next = pc.wrapping_add(2);
                if condition == C::Never {
                    assert_eq!(c.target, None);
                    sequential(flow, next);
                } else {
                    transfer(
                        flow,
                        c.target.unwrap(),
                        (condition != C::Always).then_some(next),
                        None,
                        None,
                    );
                }
                assert!(matches!(
                    decode_halfwords(first | 1, None),
                    Err(DecodeError::ReservedField { .. })
                ));
            }
        }
        for i in split_fields(10, 15) {
            for link in [false, true] {
                let c = rows.read("v810_jump", pc, i);
                let prefix = if link { 0xac00 } else { 0xa800 };
                assert_eq!(c.word, prefix | i >> 15 | ((i & 0x7fff) << 17));
                let op = if link {
                    Op::JumpAndLink(c.offset)
                } else {
                    Op::JumpRelative(c.offset)
                };
                let flow = placed::<V810>(&pc, &c.word.to_le_bytes(), op).control_flow;
                transfer(
                    flow,
                    c.target.unwrap(),
                    None,
                    link.then(|| pc.wrapping_add(4)),
                    None,
                );
            }
        }
    }
    for first in [0xa800, 0xabff, 0xac00, 0xafff] {
        for low in [1, 0xffff] {
            assert!(matches!(
                decode_halfwords(first, Some(low)),
                Err(DecodeError::ReservedField { .. })
            ));
        }
    }
    for d in [-(1 << 25) - 2, -1, 1, 1 << 25] {
        assert!(encode_halfwords(&Op::JumpRelative(d)).is_err());
        assert!(encode_halfwords(&Op::JumpAndLink(d)).is_err());
    }
}
