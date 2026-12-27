//! ARM DDI 0100I A4.1.5 and ARM7TDMI Thumb §5.19. Symbolic fields cover the
//! encodings too large to stream exhaustively through the comparison.
use arm7tdmi::{
    AnalysisPoint, ArmInstruction, Condition, ProcessorMode, ThumbInstruction, decode_arm_bytes,
    decode_thumb_bytes, encode_arm_bytes, encode_thumb_bytes,
};

use super::signed;

#[path = "../../predicates/arm.rs"]
mod predicate;

#[kani::proof]
#[kani::unwind(6)]
fn mov_condition() {
    let cc = kani::any::<u32>() & 15;
    if cc < 15 {
        let operand = kani::any::<u32>() & 4095;
        let nzcv = kani::any::<u8>() & 15;
        let decoded = predicate::mov(cc, operand);
        let expected = predicate::MASKS[cc as usize] & (1 << nzcv) != 0;
        assert_eq!(predicate::taken(decoded, nzcv), expected);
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
    let bytes = (0xea00_0000 | (u32::from(link) << 24) | raw).to_le_bytes();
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
    assert_eq!(condition, Condition::Always);
    assert_eq!(decoded, link);
    check_sum(at, 8, 4, displacement, 4 * signed(raw, 24));
    assert_eq!(encode_arm_bytes(&op).unwrap(), bytes);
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
