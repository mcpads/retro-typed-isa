//! IBM Gekko pp. 12-23 to 12-32. A link write is independent of
//! direction. A BO count test sees the decremented register.
use powerpc_gekko_750cl::{
    AnalysisPoint, ConditionRegisterBit as Bit, GeneralRegister as R, Instruction, Location as L,
    PowerPcGekko, SpecialPurposeRegister as Spr, decode_gekko_word,
};
use program_analysis::{
    RegisterAnalysis,
    memory::{Image, ImageEntry, Policy},
};

const AT: AnalysisPoint = AnalysisPoint::new(0x1000);
const CTR: L = L::SpecialPurposeRegister(Spr::Count);
const LR: L = L::SpecialPurposeRegister(Spr::Link);
const XER: L = L::SpecialPurposeRegister(Spr::Xer);
const STW: u32 = 0x90a6_0000;
const NOP: u32 = 0x6000_0000;
fn bit(n: u8) -> L {
    L::ConditionBit(Bit::new(n).unwrap())
}
fn r(n: u8) -> L {
    L::GeneralRegister(R::new(n).unwrap())
}
fn body(words: &[u32]) -> Vec<(u32, Instruction)> {
    words
        .iter()
        .enumerate()
        .map(|(j, w)| {
            let pc = 0x1000 + j as u32 * 4;
            (pc, decode_gekko_word(*w, pc).unwrap())
        })
        .collect()
}
fn analyze(words: &[u32], seeds: &[(L, u32)]) -> RegisterAnalysis<PowerPcGekko> {
    RegisterAnalysis::analyze_with_inputs(
        &body(words),
        AT,
        &[r(3), r(4), CTR, LR, XER, bit(2), bit(10), bit(31)],
        seeds,
    )
    .unwrap()
}

#[test]
fn counter_updates_on_miss_link_updates_on_both_outcomes() {
    for (ctr, eq, taken) in [(0, 1, true), (1, 1, false), (2, 0, false), (2, 1, true)] {
        // bdnztl 2,+8
        let a = analyze(&[0x4102_0009, STW, NOP], &[(CTR, ctr), (bit(2), eq)]);
        let g = a.guarded();
        assert_eq!(g.branch_taken(0), Some(taken));
        assert_eq!(g.values_after(0, &CTR), Some(vec![ctr.wrapping_sub(1)]));
        assert_eq!(g.values_after(0, &LR), Some(vec![0x1004]));
        assert_eq!(a.graph().opaque_exits().collect::<Vec<_>>(), [0]);
    }
    // BCCTR and BCLR are opaque, including when their condition is known.
    for raw in [0x4d82_0421, 0x4d82_0021] {
        let a = analyze(&[raw], &[(bit(2), 0), (CTR, 8)]);
        assert_eq!(a.guarded().branch_taken(0), Some(false));
        assert_eq!(a.guarded().values_after(0, &CTR), Some(vec![8]));
        assert_eq!(a.guarded().values_after(0, &LR), Some(vec![0x1004]));
    }
}

#[test]
fn losing_one_input_still_keeps_every_possible_arm() {
    let code = [0x4102_0008, STW, NOP];
    for bindings in [&[(CTR, 1)][..], &[(bit(2), 0)][..]] {
        assert_eq!(
            analyze(&code, bindings).guarded().branch_taken(0),
            Some(false)
        );
    }
    for bindings in [&[(CTR, 0)][..], &[(bit(2), 1)][..], &[]] {
        let a = analyze(&code, bindings);
        let g = a.guarded();
        assert_eq!(g.branch_taken(0), None);
        assert!(g.reachable(1));
        assert!(g.verify_memory(&Policy::default()).is_err());
    }
    // Unknown CMP to CR0 still sets exactly one of LT/GT/EQ.
    let a = analyze(&[0x7c03_2000, 0x4182_0008, STW, NOP], &[]);
    assert_eq!(a.guarded().flags_before(1), Some(0x033c));
    // CMP r3,r3 sets EQ even when the register is unknown.
    let a = analyze(&[0x7c03_1800, 0x4182_0008, STW, NOP], &[]);
    assert_eq!(a.guarded().flags_before(1), Some(0xc));
    assert!(a.guarded().verify_memory(&Policy::default()).is_ok());
}

#[test]
fn register_fields_are_numbered_from_the_most_significant_bit() {
    // MTCRF 0x20,r3 then MCRF cr0,cr2. Bit 10 is bit 21 of r3.
    for x in [0, 1 << 21] {
        let a = analyze(
            &[0x7c62_0120, 0x4c08_0000, 0x4182_0008, STW, NOP],
            &[(r(3), x)],
        );
        let g = a.guarded();
        assert_eq!(g.values_after(0, &bit(10)), Some(vec![x >> 21]));
        assert_eq!(g.branch_taken(2), Some(x != 0));
    }
    for (raw, target) in [(0x4c45_2982, false), (0x4c45_2a42, true)] {
        // CRXOR / CREQV 2,5,5. The shared bit is untracked.
        let a = analyze(&[raw, 0x4182_0008, STW, NOP], &[]);
        assert_eq!(a.guarded().branch_taken(1), Some(target));
    }
    // CMPLI cr7,r3,7 copies SO to BI=31, the least significant bit.
    let a = analyze(&[0x2b83_0007, 0x419f_0008, STW, NOP], &[(XER, 1 << 31)]);
    assert_eq!(a.guarded().branch_taken(1), Some(true));
}

#[test]
fn record_result_clobbers_old_cr0_even_for_an_unknown_source() {
    // ANDI. r4,r3,0x80 then BEQ.
    let code = [0x7064_0080, 0x4182_0008, STW, NOP];
    for (x, taken) in [(0x100, true), (0x80, false)] {
        let a = analyze(&code, &[(r(3), x), (bit(2), u32::from(!taken))]);
        assert_eq!(a.guarded().branch_taken(1), Some(taken));
    }
    assert_eq!(
        analyze(&code, &[(bit(2), 1)]).guarded().branch_taken(1),
        None
    );
    // ADDO. can change SO independently of the old XER.
    let a = analyze(
        &[0x7ca3_2615, 0x4183_0008, STW, NOP],
        &[(r(3), i32::MAX as u32), (r(4), 1), (XER, 0)],
    );
    assert_ne!(a.guarded().branch_taken(1), Some(false));
}

#[test]
fn seed_is_a_precondition_not_a_loop_invariant() {
    // BEQ +8 / CRSET EQ / B -8. Both directions reach the header.
    let a = analyze(&[0x4182_0008, 0x4c42_1242, 0x4bff_fff8], &[(bit(2), 0)]);
    let g = a.guarded();
    assert_eq!(g.values_before(0, &bit(2)), Some(vec![0, 1]));
    assert_eq!(g.branch_taken(0), None);
    let mut claim = g.certificate();
    claim.check(&a, &Policy::default()).unwrap();
    claim.states[0].retain(|s| s.flags & 2 == 0);
    assert!(claim.check(&a, &Policy::default()).is_err());
}

#[test]
fn image_and_independent_claim_cannot_omit_the_sequential_store() {
    let code = body(&[0x4182_0008, STW, NOP]);
    let image = Image::<PowerPcGekko>::new(&code).prepare().unwrap();
    let locations = [bit(2), bit(31)];
    let entry = |inputs| ImageEntry {
        point: AT,
        locations: &locations,
        inputs,
    };
    let yes = [(bit(2), 1)];
    let no = [(bit(2), 0)];
    let deny = Policy::default();
    let a = image.verify_guarded(AT, &locations, &yes, &deny).unwrap();
    let mut c = a.guarded().certificate();
    image.check_certificate(&entry(&yes), &c, &deny).unwrap();
    assert!(image.check_certificate(&entry(&no), &c, &deny).is_err());
    assert!(image.check_certificate(&entry(&[]), &c, &deny).is_err());
    assert!(image.verify_guarded(AT, &locations, &no, &deny).is_err());
    assert!(
        image
            .verify_guarded(AT, &locations, &[(bit(2), 2)], &deny)
            .is_err()
    );
    c.states[0][0].values[1] = Some(vec![2]);
    assert!(image.check_certificate(&entry(&yes), &c, &deny).is_err());
}
