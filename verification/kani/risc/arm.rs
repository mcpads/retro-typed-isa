//! ARM DDI 0100I A4.1.8 and A7.1.17. BLX changes execution state.
use arm946e_s::{
    AnalysisPoint as At, ArmInstruction as Arm, ExecutionState as State, ProcessorMode,
    ThumbInstruction as Thumb, decode_arm_bytes, decode_thumb_bytes, encode_arm_bytes,
    encode_thumb_bytes,
};

const MODE: ProcessorMode = ProcessorMode::Supervisor;

#[kani::proof]
#[kani::unwind(6)]
fn from_arm() {
    let pc = kani::any::<u32>();
    let n = kani::any::<u32>() & 0xff_ffff;
    let h: bool = kani::any();
    let bytes = (0xfa00_0000 | (u32::from(h) << 24) | n).to_le_bytes();
    let Ok(op @ Arm::BranchLinkExchangeImmediate { displacement }) = decode_arm_bytes(&bytes)
    else {
        panic!("expected ARM BLX")
    };
    let high = if n < (1 << 23) {
        i64::from(n)
    } else {
        i64::from(n) - (1 << 24)
    };
    let d = high * 4 + i64::from(h) * 2;
    assert_eq!(i64::from(displacement), d);
    assert_eq!(encode_arm_bytes(&op).unwrap(), bytes);
    let dest = At::arm(pc, MODE).relative_branch_target(displacement, State::Thumb);
    let sum = i64::from(pc) + 8 + d;
    assert_eq!(dest.is_some(), pc % 4 == 0 && u32::try_from(sum).is_ok());
    if let Some(at) = dest {
        assert_eq!(at, At::thumb(sum as u32, MODE));
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn from_thumb() {
    let pc = kani::any::<u32>();
    let hi = kani::any::<u16>() & 0x7ff;
    let lo = kani::any::<u16>() & 0x3ff;
    let [a, b] = (0xf000 | hi).to_le_bytes();
    let [c, d] = (0xe800 | (lo << 1)).to_le_bytes();
    let bytes = [a, b, c, d];
    let Ok(op @ Thumb::BranchLinkExchangeImmediate { displacement }) = decode_thumb_bytes(&bytes)
    else {
        panic!("expected Thumb BLX")
    };
    let high = if hi < 1024 {
        i64::from(hi)
    } else {
        i64::from(hi) - 2048
    };
    let delta = high * 4096 + i64::from(lo) * 4;
    assert_eq!(i64::from(displacement), delta);
    assert_eq!(
        encode_thumb_bytes(&op).unwrap().as_slice(),
        bytes.as_slice()
    );
    let dest = At::thumb(pc, MODE).relative_branch_target(displacement, State::Arm);
    let sum = i64::from(pc / 4) * 4 + 4 + delta;
    assert_eq!(dest.is_some(), pc % 2 == 0 && u32::try_from(sum).is_ok());
    if let Some(at) = dest {
        assert_eq!(at, At::arm(sum as u32, MODE));
    }
}
