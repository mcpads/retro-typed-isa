//! Sony VFPU User's Manual §§5.5.1–2 and VFPU Instruction Manual
//! pp. 153, 155, 157. The hardware restrictions concern the register
//! operands, independent of the availability of a binary encoding.
use allegrex::{
    Allegrex, AnalysisPoint, Assembler, AssemblerError, VfpuPrefixState, decode_word, encode_word,
};
use typed_isa_core::{StaticSemantics, TypedIsa};

const PC: u32 = 0x0880_0000;

#[track_caller]
fn check(word: u32, allowed: bool) {
    let at = AnalysisPoint::new(PC, VfpuPrefixState::inactive());
    let i = decode_word(word, PC).unwrap();
    assert!(Allegrex::form(&i).is_ok());
    assert_eq!(encode_word(&i, PC), Ok(word));
    let facts = Allegrex::semantics(&i, &at);
    let output = Assembler::new().emit(i).assemble(PC);
    assert_eq!(facts.is_ok(), allowed, "{word:08x} {facts:?}");
    match (output, facts) {
        (Ok(a), Ok(_)) => assert_eq!(a.bytes(), word.to_le_bytes()),
        (Err(AssemblerError::Semantics(a)), Err(b)) => assert_eq!(a, b),
        (result, _) => panic!("{word:08x} assembly disagrees with static checks: {result:?}"),
    }
}

#[test]
fn repeat_exception_requires_identical_views_and_an_eligible_operation() {
    // The examples on pp. 33–34 cover disjoint, partial, reversed and
    // identical overlaps. Each word is supplied separately from the codec.
    for word in [
        0xd012_8180, // vsin.q C000,C010
        0xd012_8000, // vsin.t C000,C000
        0xf204_8480, // vmscl.q M000,M100,S100
        0xf204_8080, // vmscl.q M000,M000,S100
        0xf181_8480, // vtfm4.q C000,M100,C010
        0xf008_a480, // vmmul.q M000,M100,M200
        0x6680_8000, // vcrs.t is a different operation from vcrsp.t
        0xf380_8080, // vmmov.q M000,M000
    ] {
        check(word, true);
    }
    for word in [
        0xd012_c000, // vsin.t C000,C001
        0xd012_8040, // vsin.t C001,C000
        0xd012_a080, // vsin.q C000,R000
        0xf200_8480, // vmscl.q M000,M100,S000
        0xf204_a080, // vmscl.q M000,E000,S100
        0xf184_8080, // vtfm4.q C000,M000,C100
        0xf180_8480, // vtfm4.q C000,M100,C000
        0xf004_a080, // vmmul.q M000,M000,M100
        0xf004_a0a0, // vmmul.q E000,M000,M100
        0xf380_a080, // vmmov.q M000,E000
        0xf080_0421, // vhtfm2.p R001,M100,C000 intersects at the last VT lane
    ] {
        check(word, false);
    }
}

#[test]
fn zero_fields_remain_encodable_even_with_a_repeat_hazard() {
    for word in [
        0xf280_8000,
        0xf280_8080, // VCRSP, VQMUL
        0xf080_0000,
        0xf100_0080,
        0xf180_8000, // VHTFM
        0xf080_0080,
        0xf100_8000,
        0xf180_8080, // VTFM
        0xf000_0080,
        0xf000_8000,
        0xf000_8080, // VMMUL
        0xf200_0080,
        0xf200_8000,
        0xf200_8080, // VMSCL
        0xf3a0_0080,
        0xf3a0_8000,
        0xf3a0_8080, // VROT
    ] {
        check(word, false);
    }
}

#[test]
fn homogeneous_transform_has_an_independent_destination_limit() {
    for opcode in [0xf080_0000, 0xf100_0080, 0xf180_8000] {
        for d in 0..128 {
            let bank = d / 4 % 8;
            let s = 4 * ((bank + 1) % 8);
            let t = 4 * ((bank + 2) % 8);
            check(opcode | t << 16 | s << 8 | d, d < 64);
        }
    }
    // The same upper pair/triple destinations are allowed in plain transforms.
    for word in [0xf088_04c0, 0xf108_8440] {
        check(word, true);
    }
}

#[test]
fn distinguish_unresolved_matrices_from_conflicts_and_forbidden_destinations() {
    use allegrex::SemanticError::*;
    for (word, reason) in [
        // An invalid pair-matrix origin has no specified cell mask.
        (0xf008_2184, "matrix"),
        // VROT.Q C000,S002. The scalar intersects a single destination cell.
        (0xf3a0_c080, "overlap"),
        // VSIN.Q C000,C002. The same cells start at different elements.
        (0xd012_c080, "overlap"),
        (0xf088_0440, "destination"),
    ] {
        check(word, false);
        let at = AnalysisPoint::new(PC, VfpuPrefixState::inactive());
        let i = decode_word(word, PC).unwrap();
        let err = Allegrex::semantics(&i, &at).unwrap_err();
        let kind = match err {
            UnresolvedVfpuRepeatView { .. } => "matrix",
            VfpuRepeatOverlap { .. } => "overlap",
            InvalidVhtfmDestination { .. } => "destination",
            other => panic!("{word:08x} {other}"),
        };
        assert_eq!(kind, reason, "{word:08x}");
    }
    check(0xd000_c080, true); // VMOV.Q accepts a permuted input
    check(0xd012_c0c0, true); // VSIN.Q C002,C002 has the same starting element
}
