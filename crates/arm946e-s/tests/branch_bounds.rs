// DDI 0100I A2.7 (sequential execution), A4.1.5, A7.1.13-14 and .17.
// DDI 0100E, Address Space: test the final PC+bias+offset in full precision.
use arm7tdmi::{AnalysisPoint as P, Arm7TdmiArm as A4, Arm7TdmiThumb as T4, ProcessorMode::Irq};
use arm946e_s::{Arm946EsArm as A5, Arm946EsThumb as T5};
use typed_isa_core::{StaticSemantics, UnplacedEncode};

fn check<S>(bytes: &[u8], i: S::Instruction, p: P, valid: bool)
where
    S: StaticSemantics<AnalysisPoint = P, CodeLocation = u32> + UnplacedEncode,
{
    S::with_unplaced(&i, |encoded| assert_eq!(encoded, bytes)).unwrap();
    let placed = S::with_encoded(&i, &p.location, |encoded| {
        assert!(valid, "invalid placement delivered bytes");
        assert_eq!(encoded, bytes);
    });
    assert_eq!(placed.is_ok(), valid);
    assert_eq!(
        [
            S::decode_one(bytes, &p.location).is_ok(),
            S::encode_one(&i, &p.location).is_ok(),
            S::semantics(&i, &p).is_ok()
        ],
        [valid; 3],
        "{bytes:02x?} {p:?}"
    );
}

#[test]
fn arm_signed_target_checks_include_the_pipeline_bias() {
    for (word, pc, valid) in [
        (0xeaff_fffdu32, 0, false),
        (0xebff_fffe, 0, true),
        (0xea00_0000, 0xffff_fff8, false),
        (0xeaff_ffff, 0xffff_fff8, true),
        (0xeaff_fffe, 0xffff_fffc, true),
        (0x1aff_fffe, 0xffff_fffc, false),
    ] {
        let b = word.to_le_bytes();
        check::<A4>(
            &b,
            arm7tdmi::decode_arm_bytes(&b).unwrap(),
            P::arm(pc, Irq),
            valid,
        );
        check::<A5>(
            &b,
            arm946e_s::decode_arm_bytes(&b).unwrap(),
            P::arm(pc, Irq),
            valid,
        );
    }
    for (word, pc, valid) in [
        (0xfaff_fffdu32, 0, false),
        (0xfbff_fffe, 0, true),
        (0xfa00_0000, 0xffff_fff8, false),
    ] {
        let b = word.to_le_bytes();
        check::<A5>(
            &b,
            arm946e_s::decode_arm_bytes(&b).unwrap(),
            P::arm(pc, Irq),
            valid,
        );
    }
}

#[test]
fn thumb_short_branches_pairs_and_exchange_check_the_final_target() {
    for (w, pc, valid) in [
        (0xd0fdu32, 0, false),
        (0xd0fe, 0, true),
        (0xe7fd, 0, false),
        (0xe7fe, 0, true),
        (0xf800_f400, 0, false),
        (0xf800_f400, 0x3f_fffc, true),
        (0xfffe_f7ff, 0xffff_fffc, true),
        (0xfffe_f7ff, 0xffff_fffe, false),
        (0xe7fe, 0xffff_fffe, true),
        (0xd0fe, 0xffff_fffe, false),
    ] {
        let b = w.to_le_bytes();
        let encoded = if w <= 0xffff { &b[..2] } else { &b[..] };
        check::<T4>(
            encoded,
            arm7tdmi::decode_thumb_bytes(&b).unwrap(),
            P::thumb(pc, Irq),
            valid,
        );
        check::<T5>(
            encoded,
            arm946e_s::decode_thumb_bytes(&b).unwrap(),
            P::thumb(pc, Irq),
            valid,
        );
    }
    let b = 0xe800_f400u32.to_le_bytes();
    for (pc, valid) in [(0x3f_fffa, false), (0x3f_fffe, true)] {
        check::<T5>(
            &b,
            arm946e_s::decode_thumb_bytes(&b).unwrap(),
            P::thumb(pc, Irq),
            valid,
        );
    }
}

#[test]
fn only_actual_sequential_execution_requires_a_next_address() {
    let pc = P::arm(0xffff_fffc, Irq);
    for (w, valid) in [
        (0xe1a0_0000u32, false),
        (0xe12f_ff1f, true),
        (0x112f_ff1f, false),
    ] {
        let b = w.to_le_bytes();
        check::<A4>(&b, arm7tdmi::decode_arm_bytes(&b).unwrap(), pc, valid);
        check::<A5>(&b, arm946e_s::decode_arm_bytes(&b).unwrap(), pc, valid);
    }
    let b = 0xe16f_0f11u32.to_le_bytes(); // CLZ
    check::<A5>(&b, arm946e_s::decode_arm_bytes(&b).unwrap(), pc, false);
    let p = P::thumb(0xffff_fffe, Irq);
    for (w, valid) in [(0x46c0u16, false), (0x4700, true)] {
        let b = w.to_le_bytes();
        check::<T4>(&b, arm7tdmi::decode_thumb_bytes(&b).unwrap(), p, valid);
        check::<T5>(&b, arm946e_s::decode_thumb_bytes(&b).unwrap(), p, valid);
    }
}
