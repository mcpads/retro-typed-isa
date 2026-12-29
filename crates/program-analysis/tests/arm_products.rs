//! DDI 0100I A4.1.34, .40, .76, .87, .128 and .129.
//! The accumulator is an input even when a destination aliases Rs.
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiArm, Condition, Location, ProcessorMode, Register, decode_arm_bytes,
};
use program_analysis::RegisterAnalysis;

const AT: AnalysisPoint = AnalysisPoint::arm(0, ProcessorMode::Irq);
fn r(n: u8) -> Location {
    Location::Register(AT.register_location(Register::new(n).unwrap()))
}
fn arm(words: &[u32], inputs: &[(Location, u32)]) -> RegisterAnalysis<Arm7TdmiArm> {
    let code: Vec<_> = words
        .iter()
        .enumerate()
        .map(|(i, w)| (4 * i as u32, decode_arm_bytes(&w.to_le_bytes()).unwrap()))
        .collect();
    RegisterAnalysis::analyze_with_inputs(&code, AT, &[r(0), r(1), r(2), r(3)], inputs).unwrap()
}

#[test]
fn signed_unsigned_and_accumulated_products_read_the_old_pair() {
    // Rm=r0, Rs=r1, RdLo=r2, RdHi=r3. (-1)*2 plus 2 cancels
    // in 64 bits only for the signed interpretation.
    let inputs = [(r(0), u32::MAX), (r(1), 2), (r(2), 2), (r(3), 0)];
    for (word, lo, hi) in [
        (0xe093_2190, 0xffff_fffe, 1),        // UMULLS
        (0xe0d3_2190, 0xffff_fffe, u32::MAX), // SMULLS
        (0xe0b3_2190, 0, 2),                  // UMLALS
        (0xe0f3_2190, 0, 0),                  // SMLALS
    ] {
        let a = arm(&[word, 0xe1a0_0000], &inputs);
        assert_eq!(a.after(0, &r(2)).unwrap().constant, Some(lo));
        assert_eq!(a.after(0, &r(3)).unwrap().constant, Some(hi));
        let p = a.arm_predicates();
        assert_eq!(
            p.condition_before(1, Condition::Equal),
            Some(lo == 0 && hi == 0)
        );
        assert_eq!(
            p.condition_before(1, Condition::Negative),
            Some(hi >= 1 << 31)
        );
    }
    // UMLAL r2,r3,r0,r2. Both the addend and the right factor use old r2.
    let a = arm(&[0xe0a3_2290], &inputs);
    assert_eq!(a.guarded().values_after(0, &r(2)), Some(vec![0]));
    assert_eq!(a.guarded().values_after(0, &r(3)), Some(vec![2]));
}

#[test]
fn skipped_and_missing_addends_cannot_supply_a_product() {
    // CMP r0,#1 then MLAEQS r2,r0,r1,r2 then MOV r0,r0.
    let code = [0xe350_0001, 0x0032_2190, 0xe1a0_0000];
    for (x, result, flags) in [(0, 7, 1 << 8), (1, 10, 0x0005)] {
        let a = arm(&code, &[(r(0), x), (r(1), 3), (r(2), 7)]);
        assert_eq!(a.after(1, &r(2)).unwrap().constant, None);
        let g = a.guarded();
        assert_eq!(g.values_after(1, &r(2)), Some(vec![result]));
        assert_eq!(g.flags_before(2), Some(flags));
    }
    let a = arm(&code, &[(r(0), 1), (r(1), 3)]);
    assert_eq!(a.guarded().values_after(1, &r(2)), None);
    // V survives CMP. Allow both values of each flag the MLA can write.
    assert_eq!(a.guarded().flags_before(2), Some(0x5555));
    assert_eq!(
        a.arm_predicates().condition_before(2, Condition::Equal),
        None
    );
}
