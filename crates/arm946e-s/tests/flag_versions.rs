// ARM DDI 0100I, A4.1.34 MLA, A4.1.40 MUL, A4.1.76 SMLAL and
// the long-multiply C and V notes, A7 Thumb MUL, A4.1.35 MOV.
// A write here includes an architecturally unpredictable result.
use arm7tdmi::{Arm7TdmiArm, Arm7TdmiThumb};
use arm946e_s::{
    AnalysisPoint, Arm946EsArm, Arm946EsThumb, Flag::*, InstructionSemantics, Location,
    ProcessorMode::Irq, StatusLocation,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
    StaticSemantics,
};

fn outputs(f: &InstructionSemantics) -> Vec<arm946e_s::Flag> {
    [Negative, Zero, Carry, Overflow, Saturation]
        .into_iter()
        .filter(|&flag| {
            f.location_accesses
                .iter()
                .any(|x| x.kind == Write && x.location == Location::Flag(flag))
        })
        .collect()
}

fn arm(w: u32) -> [InstructionSemantics; 2] {
    let at = AnalysisPoint::arm(0, Irq);
    [
        Arm7TdmiArm::decode_with_semantics(&w.to_le_bytes(), &at)
            .unwrap()
            .1,
        Arm946EsArm::decode_with_semantics(&w.to_le_bytes(), &at)
            .unwrap()
            .1,
    ]
}

#[test]
fn v4_multiply_can_clobber_previously_live_flags() {
    for (w, long) in [
        (0xe014_0291, false),
        (0xe034_3291, false),
        (0xe094_3291, true),
        (0xe0b4_3291, true),
        (0xe0d4_3291, true),
        (0xe0f4_3291, true),
    ] {
        let [v4, v5] = arm(w);
        assert_eq!(outputs(&v5), [Negative, Zero]);
        if long {
            assert_eq!(outputs(&v4), [Negative, Zero, Carry, Overflow]);
        } else {
            assert_eq!(outputs(&v4), [Negative, Zero, Carry]);
        }
        for f in arm(w & !(1 << 20)) {
            assert!(outputs(&f).is_empty());
        }
    }
}

#[test]
fn conditional_multiply_keeps_the_predicate_input_in_both_profiles() {
    for f in arm(0x20d4_3291) {
        // SMULLCSS
        assert!(
            f.location_accesses
                .iter()
                .any(|x| x.location == Location::Flag(Carry)
                    && x.kind == Read
                    && x.occurrence == Always)
        );
        assert!(
            f.location_accesses
                .iter()
                .filter(|x| x.kind == Write)
                .all(|x| x.occurrence == Conditional)
        );
    }
}

#[test]
fn thumb_multiply_preserves_carry_only_from_v5() {
    let at = AnalysisPoint::thumb(0, Irq);
    let bytes = 0x4341u16.to_le_bytes();
    let v4 = Arm7TdmiThumb::decode_with_semantics(&bytes, &at).unwrap().1;
    let v5 = Arm946EsThumb::decode_with_semantics(&bytes, &at).unwrap().1;
    assert_eq!(outputs(&v5), [Negative, Zero]);
    assert_eq!(outputs(&v4), [Negative, Zero, Carry]);
}

#[test]
fn s_with_pc_restores_status_in_place_of_alu_flags() {
    for (w, carry) in [
        (0xe1b0_f00e, false),
        (0xe1b0_f06e, true),
        (0xe25e_f004, false),
        (0xe2be_f004, true),
    ] {
        for f in arm(w) {
            let has = |k, l| {
                f.location_accesses
                    .iter()
                    .any(|x| x.kind == k && x.location == l)
            };
            assert!(has(Read, Location::Status(StatusLocation::Saved(Irq))));
            assert!(has(Write, Location::Status(StatusLocation::Current)));
            assert_eq!(has(Read, Location::Flag(Carry)), carry);
            assert!(outputs(&f).is_empty());
        }
    }
}
