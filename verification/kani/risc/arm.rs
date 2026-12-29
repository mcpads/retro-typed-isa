//! ARM DDI 0100I A4.1.8 and A7.1.17 (BLX), A7.1.45 (Thumb MUL).
use arm946e_s::{
    AnalysisPoint as At, ArmInstruction as Arm, ExecutionState as State, ProcessorMode,
    ThumbInstruction as Thumb, decode_arm_bytes, decode_thumb_bytes, encode_arm_bytes,
    encode_thumb_bytes,
};

const MODE: ProcessorMode = ProcessorMode::Supervisor;

// The six operand bits are two octal digits. Equal digits occur exactly
// at multiples of nine (ThumbMultiply.diagonal). Test both codecs with
// independent inputs, including deliberate construction of an invalid op.
#[kani::proof]
#[kani::unwind(6)]
fn thumb_mul_operands() {
    use arm7tdmi::{DecodeError, LowRegister, ThumbAluOperation, ThumbInstruction};
    let digits = kani::any::<u8>() & 63;
    let bytes = [0x40 + digits, 0x43];
    let op = ThumbInstruction::Alu {
        operation: ThumbAluOperation::Multiply,
        destination: LowRegister::new(digits % 8).unwrap(),
        source: LowRegister::new(digits / 8).unwrap(),
    };
    let decoded = arm7tdmi::decode_thumb_bytes(&bytes);
    let encoded = arm7tdmi::encode_thumb_bytes(&op);
    if digits % 9 == 0 {
        assert!(matches!(
            decoded,
            Err(DecodeError::UnpredictableEncoding { width: 16, value })
            if value == u32::from(u16::from_le_bytes(bytes))
        ));
        assert!(encoded.is_err());
    } else {
        assert_eq!(decoded.unwrap(), op);
        assert_eq!(encoded.unwrap().as_slice(), &bytes);
    }
}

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

// ARM DDI 0100I A2.4. Each register keeps its identity across both
// execution states. Compare two independently chosen modes and names.
#[path = "../../predicates/banks.rs"]
mod banks;

#[kani::proof]
fn storage() {
    use arm7tdmi::Register;
    let i = kani::any::<usize>() & 7;
    let j = kani::any::<usize>() & 7;
    if i == 7 || j == 7 {
        return;
    }
    let a = banks::MODES[i].1;
    let b = banks::MODES[j].1;
    let x = kani::any::<u8>() & 15;
    let y = kani::any::<u8>() & 15;
    let arm = At::arm(kani::any::<u32>() & !3, a);
    let thumb = At::thumb(kani::any::<u32>() & !1, b);
    let left = arm.register_location(Register::new(x).unwrap());
    let right = thumb.register_location(Register::new(y).unwrap());
    assert_eq!(left == right, x == y && banks::shared(a, b, x));
}

#[kani::proof]
#[kani::unwind(5)]
fn clz() {
    let cc = kani::any::<u32>() & 15;
    let d = kani::any::<u32>() & 15;
    let m = kani::any::<u32>() & 15;
    if cc == 15 || d == 15 || m == 15 {
        return;
    }
    let bytes = ((cc << 28) | 0x016f_0f10 | (d << 12) | m).to_le_bytes();
    // Choose the condition by the architectural field, independently
    // of both the Rust discriminant and the decoder.
    use arm7tdmi::{Condition::*, Register};
    let condition = [
        Equal,
        NotEqual,
        CarrySet,
        CarryClear,
        Negative,
        PositiveOrZero,
        Overflow,
        NoOverflow,
        UnsignedHigher,
        UnsignedLowerOrSame,
        SignedGreaterOrEqual,
        SignedLessThan,
        SignedGreaterThan,
        SignedLessOrEqual,
        Always,
    ][cc as usize];
    let op = Arm::CountLeadingZeros {
        condition,
        destination: Register::new(d as u8).unwrap(),
        source: Register::new(m as u8).unwrap(),
    };
    let nzcv = kani::any::<u8>() & 15;
    assert_eq!(
        crate::predicate::taken(condition, nzcv),
        crate::predicate::MASKS[cc as usize] & (1 << nzcv) != 0
    );
    assert_eq!(encode_arm_bytes(&op).unwrap(), bytes);
}
