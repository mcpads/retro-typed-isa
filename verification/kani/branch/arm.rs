//! ARM DDI 0100I A4.1.5 and ARM7TDMI Thumb §5.19. Symbolic fields cover the
//! encodings too large to stream exhaustively through the comparison.
use arm7tdmi::{
    AnalysisPoint, ArmInstruction, Condition, ProcessorMode, ThumbInstruction, decode_arm_bytes,
    decode_thumb_bytes, encode_arm_bytes, encode_thumb_bytes,
};

use super::signed;

use crate::predicate;

fn decision(cc: u32, decoded: Condition) {
    let nzcv = kani::any::<u8>() & 15;
    let expected = predicate::MASKS[cc as usize] & (1 << nzcv) != 0;
    assert_eq!(predicate::taken(decoded, nzcv), expected);
}

#[kani::proof]
#[kani::unwind(6)]
fn mov_condition() {
    let cc = kani::any::<u32>() & 15;
    if cc < 15 {
        let operand = kani::any::<u32>() & 4095;
        decision(cc, predicate::mov(cc, operand));
    }
}

fn check_sum(at: AnalysisPoint, bias: i64, step: u32, displacement: i32, expected: i64) {
    assert_eq!(i64::from(displacement), expected);
    let sum = i64::from(at.location) + bias + expected;
    let dest = at.relative_branch_target(displacement, at.state);
    let valid = at.location % step == 0 && (0..=i64::from(u32::MAX)).contains(&sum);
    assert_eq!(dest.is_some(), valid);
    if let Some(d) = dest {
        assert_eq!(i64::from(d.location), sum);
        assert_eq!(d.state, at.state);
        assert_eq!(d.mode, at.mode);
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn arm24() {
    let at = AnalysisPoint::arm(kani::any(), ProcessorMode::Irq);
    let raw = kani::any::<u32>() & 0x00ff_ffff;
    let link: bool = kani::any();
    let cc = kani::any::<u32>() & 15;
    if cc == 15 {
        return;
    }
    let bytes = ((cc << 28) | 0x0a00_0000 | (u32::from(link) << 24) | raw).to_le_bytes();
    let Ok(
        op @ ArmInstruction::Branch {
            condition,
            link: decoded,
            displacement,
        },
    ) = decode_arm_bytes(&bytes)
    else {
        panic!("B/BL must decode")
    };
    decision(cc, condition);
    assert_eq!(decoded, link);
    check_sum(at, 8, 4, displacement, 4 * signed(raw, 24));
    assert_eq!(encode_arm_bytes(&op).unwrap(), bytes);
}

#[kani::proof]
#[kani::unwind(8)]
fn thumb8() {
    let cc = kani::any::<u8>() & 15;
    if cc >= 14 {
        return;
    }
    let d: i8 = kani::any();
    let bytes = [d as u8, 0xd0 | cc];
    let Ok(
        op @ ThumbInstruction::ConditionalBranch {
            condition,
            displacement,
        },
    ) = decode_thumb_bytes(&bytes)
    else {
        panic!("expected conditional B")
    };
    decision(u32::from(cc), condition);
    check_sum(
        AnalysisPoint::thumb(kani::any(), ProcessorMode::Irq),
        4,
        2,
        i32::from(displacement),
        2 * i64::from(d),
    );
    assert_eq!(
        encode_thumb_bytes(&op).unwrap().as_slice(),
        bytes.as_slice()
    );
}

// This placement admits the whole displacement range. Check the
// condition reads on the typed form independently of the decoder.
#[kani::proof]
#[kani::unwind(5)]
fn thumb_zc() {
    use Condition::*;
    let d = kani::any();
    check_flags(0, Equal, d);
    check_flags(1, NotEqual, d);
    check_flags(2, CarrySet, d);
    check_flags(3, CarryClear, d);
}

#[kani::proof]
#[kani::unwind(5)]
fn thumb_nv() {
    use Condition::*;
    let d = kani::any();
    check_flags(4, Negative, d);
    check_flags(5, PositiveOrZero, d);
    check_flags(6, Overflow, d);
    check_flags(7, NoOverflow, d);
}

#[kani::proof]
#[kani::unwind(5)]
fn thumb_two_flags() {
    use Condition::*;
    let d = kani::any();
    check_flags(8, UnsignedHigher, d);
    check_flags(9, UnsignedLowerOrSame, d);
    check_flags(10, SignedGreaterOrEqual, d);
    check_flags(11, SignedLessThan, d);
}

#[kani::proof]
#[kani::unwind(5)]
fn thumb_three_flags() {
    use Condition::*;
    let d = kani::any();
    check_flags(12, SignedGreaterThan, d);
    check_flags(13, SignedLessOrEqual, d);
}

fn check_flags(cc: u8, condition: Condition, d: i8) {
    use arm7tdmi::{Arm7TdmiThumb, Flag, Location};
    use typed_isa_core::StaticSemantics;
    decision(u32::from(cc), condition);
    let op = ThumbInstruction::ConditionalBranch {
        condition,
        displacement: 2 * i16::from(d),
    };
    let at = AnalysisPoint::thumb(0x1000, ProcessorMode::Irq);
    let facts = Arm7TdmiThumb::semantics(&op, &at).unwrap();
    let flags = crate::inputs::reads(&facts.location_accesses, |loc| match loc {
        Location::Flag(Flag::Zero) => 4,
        Location::Flag(Flag::Negative) => 8,
        Location::Flag(Flag::Carry) => 2,
        Location::Flag(Flag::Overflow) => 1,
        _ => panic!("unexpected conditional B input"),
    });
    assert_eq!(flags, crate::inputs::ARM[usize::from(cc >> 1)]);
}

#[kani::proof]
#[kani::unwind(6)]
fn thumb22() {
    let at = AnalysisPoint::thumb(kani::any(), ProcessorMode::Irq);
    let high = kani::any::<u16>() & 0x7ff;
    let low = kani::any::<u16>() & 0x7ff;
    let [a, b] = (0xf000 | high).to_le_bytes();
    let [c, d] = (0xf800 | low).to_le_bytes();
    let bytes = [a, b, c, d];
    let Ok(op @ ThumbInstruction::BranchLink { displacement }) = decode_thumb_bytes(&bytes) else {
        panic!("Thumb BL must decode")
    };
    check_sum(
        at,
        4,
        2,
        displacement,
        4096 * signed(u32::from(high), 11) + 2 * i64::from(low),
    );
    assert_eq!(
        encode_thumb_bytes(&op).unwrap().as_slice(),
        bytes.as_slice()
    );
}
