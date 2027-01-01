//! First-instruction boundaries, starting from a byte stream. Neither
//! expected identity nor length comes from an encoder or a decode helper.
use arm7tdmi::{
    Arm7TdmiThumb as Thumb, DecodeError, LowRegister, ThumbImmediateOperation as Imm,
    ThumbInstruction as Op,
};
use typed_isa_core::TypedIsa;

// ARM DDI 0100I A7.1.42. MOVS occupies the first halfword only.
// Even a following apparent long-branch suffix is a separate instruction.
#[kani::proof]
#[kani::unwind(6)]
fn movs() {
    let r = kani::any::<u8>() % 8;
    let bytes = [kani::any(), 0x20 + r, kani::any(), kani::any()];
    let pc: u32 = kani::any();
    let mut calls = 0;
    let result = Thumb::with_decoded(&bytes, &pc, |op, prefix| {
        calls += 1;
        assert_eq!(prefix, &bytes[..2]);
        assert_eq!(
            op,
            Op::Immediate {
                operation: Imm::Move,
                register: LowRegister::new(r).unwrap(),
                immediate: bytes[0],
            }
        );
        37
    });
    if pc % 2 == 1 {
        assert_eq!(calls, 0);
        assert!(
            matches!(result, Err(DecodeError::UnalignedAddress { location, alignment: 2 }) if location == pc)
        );
    } else if u64::from(pc) + 2 >= 1 << 32 {
        assert_eq!(calls, 0);
        assert!(
            matches!(result, Err(DecodeError::UnpredictableEncoding { width: 16, value }) if value == u32::from(bytes[0]) + 256 * u32::from(bytes[1]))
        );
    } else {
        assert_eq!(calls, 1);
        assert_eq!(result.unwrap(), 37);
    }
}

// ARM DDI 0100I A7.1.17. The first tag selects the pair. At this
// interior address all legal signed displacements are representable.
#[kani::proof]
#[kani::unwind(6)]
fn bl_prefix() {
    let first = 0xf000 + kani::any::<u16>() % 2048;
    let second = kani::any::<u16>();
    let [a, b] = first.to_le_bytes();
    let [c, d] = second.to_le_bytes();
    let bytes = [a, b, c, d, kani::any()];
    let n = usize::from(kani::any::<u8>() % 6);
    let mut calls = 0;
    let result = Thumb::with_decoded(&bytes[..n], &0x0200_0000, |op, prefix| {
        calls += 1;
        assert_eq!(prefix, &bytes[..4]);
        let upper = i32::from(first) - if first < 0xf400 { 0xf000 } else { 0xf800 };
        let distance = 4096 * upper + 2 * (i32::from(second) - 0xf800);
        assert_eq!(
            op,
            Op::BranchLink {
                displacement: distance
            }
        );
        19
    });
    if n < 4 {
        assert_eq!(calls, 0);
        assert!(
            matches!(result, Err(DecodeError::UnexpectedEnd { needed, got })
            if got == n && needed == if n < 2 { 2 } else { 4 })
        );
    } else if second < 0xf800 {
        assert_eq!(calls, 0);
        assert!(
            matches!(result, Err(DecodeError::ReservedEncoding { width: 16, value }) if value == u32::from(first))
        );
    } else {
        assert_eq!(calls, 1);
        assert_eq!(result.unwrap(), 19);
    }
}
