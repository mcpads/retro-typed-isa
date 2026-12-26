//! MIPS32 Vol. II MOVZ and MOVN, supported on PSP.
use allegrex::{
    Allegrex as C, AnalysisPoint, GeneralRegister as R, Location as L, VfpuPrefixState,
};
use typed_isa_core::{AccessKind as K, AccessOccurrence as O, StaticSemantics};
fn facts(word: u32) -> allegrex::InstructionSemantics {
    C::decode_with_semantics(
        &word.to_le_bytes(),
        &AnalysisPoint::new(0x1000, VfpuPrefixState::inactive()),
    )
    .unwrap()
    .1
}
fn access(w: u32, r: R, k: K) -> Option<O> {
    facts(w)
        .location_accesses
        .into_iter()
        .find(|x| x.location == L::GeneralRegister(r) && x.kind == k)
        .map(|x| x.occurrence)
}
#[test]
fn zero_determines_movz_and_movn_but_an_unknown_predicate_is_read_unconditionally() {
    for (w, expected) in [
        (0x0080080a, Some(O::Always)),
        (0x0080080b, None),
        (0x0085080a, Some(O::Conditional)),
        (0x0085080b, Some(O::Conditional)),
    ] {
        assert_eq!(access(w, R::AT, K::Write), expected);
        assert_eq!(access(w, R::A0, K::Read), expected);
    }
    assert_eq!(access(0x0085080a, R::A1, K::Read), Some(O::Always));
    assert_eq!(access(0x0084080b, R::A0, K::Read), Some(O::Always));
}
