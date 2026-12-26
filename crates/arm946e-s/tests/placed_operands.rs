// DDI 0100I A4.1.23, .26, .28, .30, .102, .104 and A7.1.19.
// Byte-only helpers preserve the encoding. All three placed paths
// must agree on the operand when R15 supplies the base.
use arm946e_s::{
    AnalysisPoint, Arm946EsArm as Arm, Arm946EsThumb as Thumb, ProcessorMode::Irq,
    decode_arm_bytes, decode_thumb_bytes,
};
use typed_isa_core::{StaticSemantics, TypedIsa};

fn word(w: u32, pc: u32, valid: bool) {
    let b = w.to_le_bytes();
    let i = decode_arm_bytes(&b).unwrap();
    assert_eq!(
        [
            Arm::decode_one(&b, &pc).is_ok(),
            Arm::encode_one(&i, &pc).is_ok(),
            Arm::semantics(&i, &AnalysisPoint::arm(pc, Irq)).is_ok()
        ],
        [valid; 3],
        "{pc:#x} {w:#x}"
    );
}

#[test]
fn placed_profile_preserves_v4_literal_alignment_requirements() {
    for i in 0..8 {
        word(0xe59f_f000 | i, 0x1000, i % 4 == 0);
        word(0xe59f_0000 | i, 0x1000, true); // rotation
        word(0xe1df_00b0 | i, 0x1000, i % 2 == 0);
        word(0xe1cf_00b0 | i, 0x1000, i % 2 == 0);
        word(0xe1df_00f0 | i, 0x1000, i % 2 == 0);
        word(0xe1df_00d0 | i, 0x1000, true); // signed byte
    }
}

#[test]
fn pre_v6_doublewords_need_eight_byte_alignment() {
    for op in [0xe1cf_00d0, 0xe1cf_00f0, 0xe14f_00d0, 0xe14f_00f0] {
        for i in 0..8 {
            word(op | i, 0x1000, i == 0);
            word(op | i, 0x1004, i == 4);
        }
    }
}

#[test]
fn thumb_bx_pc_reads_pc_plus_four_without_rounding() {
    let b = 0x4778u16.to_le_bytes();
    let i = decode_thumb_bytes(&b).unwrap();
    for pc in [0x1000, 0x1002] {
        assert_eq!(
            [
                Thumb::decode_one(&b, &pc).is_ok(),
                Thumb::encode_one(&i, &pc).is_ok(),
                Thumb::semantics(&i, &AnalysisPoint::thumb(pc, Irq)).is_ok()
            ],
            [pc == 0x1000; 3]
        );
    }
}
