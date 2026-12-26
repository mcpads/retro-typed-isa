//! IBM Gekko ch. 12 and PowerPC 750CL, BC/BCLR/BCCTR, TW/TWI,
//! integer compares, ADDI/ADDIS, TLBIE and RLWIMI. Bit 0 is the MSB.
use powerpc_gekko_750cl::{
    self as p, AnalysisPoint, Location as L, PowerPc750Cl, PowerPcGekko,
    SpecialPurposeRegister as Spr,
};
use typed_isa_core::{
    AccessKind as K, AccessOccurrence as O, ControlAction as A, ControlBoundary as B,
    StaticSemantics,
};

fn facts(word: u32) -> p::InstructionSemantics {
    let b = word.to_be_bytes();
    let at = AnalysisPoint::new(0x1000);
    let a = PowerPc750Cl::decode_with_semantics(&b, &at).unwrap().1;
    let b = PowerPcGekko::decode_with_semantics(&b, &at).unwrap().1;
    assert_eq!(a, b);
    a
}
fn gpr(n: u8) -> L {
    L::GeneralRegister(p::GeneralRegister::new(n).unwrap())
}
fn access(f: &p::InstructionSemantics, l: L, k: K) -> Option<O> {
    f.location_accesses
        .iter()
        .find(|x| x.location == l && x.kind == k)
        .map(|x| x.occurrence)
}
#[test]
fn signed_and_unsigned_trap_conditions_can_overlap() {
    for (word, trap) in [
        (0x7c00_0008, None),                 // no relation selected
        (0x7c84_2008, Some(O::Always)),      // TW EQ,r4,r4
        (0x7f04_2008, None),                 // TW LT|GT,r4,r4
        (0x7f84_2808, Some(O::Always)),      // all signed outcomes
        (0x7ce4_2808, Some(O::Always)),      // all unsigned outcomes
        (0x7c84_2808, Some(O::Conditional)), // EQ with independent sources
        (0x0c41_0000, None),                 // unsigned less than zero
        (0x0c21_ffff, None),                 // unsigned greater than 0xffffffff
        (0x0ca1_0000, Some(O::Always)),      // unsigned greater than zero or equal
        (0x0c61_ffff, Some(O::Conditional)), // unsigned not equal
    ] {
        let f = facts(word);
        assert_eq!(
            matches!(
                f.control_flow.action,
                A::Boundary(B::Trap {
                    kind: p::Boundary::Trap,
                    ..
                })
            ),
            trap.is_some(),
            "{word:08x}"
        );
        assert_eq!(
            f.control_flow.fallthrough,
            (trap != Some(O::Always)).then_some(AnalysisPoint::new(0x1004))
        );
        for r in [Spr::SaveRestore0, Spr::SaveRestore1] {
            assert_eq!(access(&f, L::SpecialPurposeRegister(r), K::Write), trap);
        }
    }
}
#[test]
fn trap_and_tlbie_inputs_are_never_written() {
    for word in [0x7c84_2808, 0x0c84_ffff, 0x7c00_2264] {
        let f = facts(word);
        assert_eq!(access(&f, gpr(4), K::Read), Some(O::Always));
        assert!(
            !f.location_accesses
                .iter()
                .any(|x| matches!(x.location, L::GeneralRegister(_)) && x.kind == K::Write),
            "{word:08x}"
        );
    }
}
#[test]
fn all_word_compares_copy_summary_overflow() {
    for word in [0x7c04_2800, 0x7c04_2840, 0x2804_ffff, 0x2c04_ffff] {
        assert_eq!(
            access(
                &facts(word),
                L::IntegerExceptionField(p::IntegerExceptionField::SummaryOverflow),
                K::Read
            ),
            Some(O::Always)
        );
    }
}
#[test]
fn word_compares_reject_the_reserved_bit_and_doubleword_length() {
    for word in [0x7c04_2800, 0x7c04_2840, 0x2804_ffff, 0x2c04_ffff] {
        for bit in [1 << 21, 1 << 22] {
            assert!(p::decode_750cl_word(word | bit, 0).is_err());
            assert!(p::decode_gekko_word(word | bit, 0).is_err());
        }
    }
}
#[test]
fn only_the_immediate_add_forms_with_a_zero_base_ignore_r0() {
    for (op, read) in [
        (0x38200001, false),
        (0x3c200001, false),
        (0x30200001, true),
        (0x34200001, true),
    ] {
        assert_eq!(
            access(&facts(op), gpr(0), K::Read),
            read.then_some(O::Always)
        );
    }
}
#[test]
fn a_full_rotating_insert_needs_no_prior_destination() {
    for (mb, me, old) in [(0, 31, false), (5, 4, false), (5, 3, true), (0, 0, true)] {
        let f = facts(0x5041_0000 | mb << 6 | me << 1);
        assert_eq!(access(&f, gpr(1), K::Read), old.then_some(O::Always));
        assert_eq!(access(&f, gpr(2), K::Read), Some(O::Always));
        assert_eq!(access(&f, gpr(1), K::Write), Some(O::Always));
    }
}
