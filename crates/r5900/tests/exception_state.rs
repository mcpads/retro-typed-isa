//! EE Core User's Manual v6 p. 76 (EXL) and EE Core ISA p. 316 (ERET).
use r5900::{AnalysisPoint, Location as L, R5900, SystemControlRegister as C};
use typed_isa_core::{AccessKind as K, AccessOccurrence as O, StaticSemantics};
fn modes(word: u32, r: C) -> Vec<(K, O)> {
    R5900::decode_with_semantics(&word.to_le_bytes(), &AnalysisPoint::new(0x1000))
        .unwrap()
        .1
        .location_accesses
        .into_iter()
        .filter(|a| a.location == L::SystemControl(r))
        .map(|x| (x.kind, x.occurrence))
        .collect()
}
#[test]
fn erl_selects_either_epc_or_error_epc() {
    for pc in [C::ExceptionProgramCounter, C::ErrorExceptionProgramCounter] {
        assert_eq!(modes(0x4200_0018, pc), [(K::Read, O::Conditional)]);
    }
}
#[test]
fn a_nested_exception_does_not_replace_epc() {
    for word in [0xc, 0xd] {
        assert_eq!(
            modes(word, C::ExceptionProgramCounter),
            [(K::Write, O::Conditional)]
        );
        // Pending interrupts survive the update of ExcCode.
        assert_eq!(
            modes(word, C::Cause),
            [(K::Read, O::Always), (K::Write, O::Always)]
        );
    }
}
