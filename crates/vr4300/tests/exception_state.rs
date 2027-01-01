//! NEC U10504EJ7V0UM00 ch. 3, §§5.4.7 and 6.3.7, LL/LLD, SC/SCD, ERET.
use typed_isa_core::{AccessKind as K, AccessOccurrence as O, StaticSemantics};
use vr4300::{
    AnalysisPoint, Cp0Register as C, ImplicitState::LoadLinkedReservation, Location as L,
    Vr4300Fr0, Vr4300Fr1,
};
fn modes(word: u32, loc: L) -> Vec<(K, O)> {
    let b = word.to_be_bytes();
    let p = AnalysisPoint::new(0x1000);
    let a = Vr4300Fr0::decode_with_semantics(&b, &p).unwrap().1;
    let b = Vr4300Fr1::decode_with_semantics(&b, &p).unwrap().1;
    assert_eq!(a.location_accesses, b.location_accesses);
    a.location_accesses
        .iter()
        .filter(|x| x.location == loc)
        .map(|x| (x.kind, x.occurrence))
        .collect()
}
#[test]
fn link_address_is_written_even_when_the_load_destination_is_zero() {
    for op in [0xc080_0000, 0xd080_0000] {
        assert_eq!(
            modes(op, L::Cp0(C::LoadLinkedAddress)),
            [(K::Write, O::Always)]
        );
        assert_eq!(
            modes(op, L::Implicit(LoadLinkedReservation)),
            [(K::Write, O::Always)]
        );
    }
}
#[test]
fn sc_tests_llbit_and_eret_clears_it() {
    let llbit = L::Implicit(LoadLinkedReservation);
    for op in [0xe081_0000, 0xf081_0000] {
        assert_eq!(modes(op, llbit), [(K::Read, O::Always)]);
        assert!(modes(op, L::Cp0(C::LoadLinkedAddress)).is_empty());
    }
    assert_eq!(modes(0x4200_0018, llbit), [(K::Write, O::Always)]);
}
#[test]
fn erl_selects_one_return_pc_and_exl_can_preserve_epc() {
    for pc in [C::ExceptionProgramCounter, C::ErrorExceptionProgramCounter] {
        assert_eq!(modes(0x4200_0018, L::Cp0(pc)), [(K::Read, O::Conditional)]);
    }
    for word in [0xc, 0xd] {
        assert_eq!(
            modes(word, L::Cp0(C::ExceptionProgramCounter)),
            [(K::Write, O::Conditional)]
        );
        // Pending interrupts survive the update of ExcCode.
        assert_eq!(
            modes(word, L::Cp0(C::Cause)),
            [(K::Read, O::Always), (K::Write, O::Always)]
        );
    }
}
