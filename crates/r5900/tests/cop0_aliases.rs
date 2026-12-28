//! EE Core 6.0, MFC0/MTC0 with rd=24/25 and the zero selector,
//! and the named MFBPC/MTBPC and MFPS/MTPS instruction diagrams.
use r5900::{
    AnalysisPoint, DebugRegister as D, GeneralRegister as G, Instruction, InstructionForm::*,
    Location as L, Operands as O, PerformanceCounter, R5900, SystemControlRegister as C,
    decode_word, encode_word,
};
use typed_isa_core::{
    AccessKind::*, AccessOccurrence::Always, LocationAccess, StaticSemantics, StorageRelation::*,
};

#[test]
fn generic_and_named_transfers_have_one_physical_location() {
    for (control, place, other) in [
        (
            C::Debug,
            L::Debug(D::BreakpointControl),
            L::Debug(D::InstructionAddress),
        ),
        (
            C::Performance,
            L::PerformanceControl,
            L::PerformanceCounter(PerformanceCounter::new(0).unwrap()),
        ),
    ] {
        let generic = L::SystemControl(control);
        assert_eq!(R5900::storage_relation(&generic, &place), Same);
        assert_eq!(R5900::storage_relation(&place, &generic), Same);
        assert_eq!(R5900::storage_relation(&generic, &other), Disjoint);
    }
}

#[test]
fn both_spellings_encode_the_same_word_and_report_the_same_facts() {
    let mut mismatches = [0; 4];
    for t in 0..32u32 {
        let general = G::new(t as u8).unwrap();
        let p = O::Performance {
            general,
            counter: PerformanceCounter::new(0).unwrap(),
        };
        let bpc = L::Debug(D::BreakpointControl);
        let ccr = L::PerformanceControl;
        for (row, (base, control, form, named_form, named_operands, location, kind)) in [
            (
                0x4000_c000,
                C::Debug,
                Mfc0,
                Mfbpc,
                O::GeneralDestination {
                    destination: general,
                },
                bpc,
                Read,
            ),
            (
                0x4080_c000,
                C::Debug,
                Mtc0,
                Mtbpc,
                O::GeneralSource { source: general },
                bpc,
                Write,
            ),
            (
                0x4000_c800,
                C::Performance,
                Mfc0,
                Mfps,
                p.clone(),
                ccr,
                Read,
            ),
            (0x4080_c800, C::Performance, Mtc0, Mtps, p, ccr, Write),
        ]
        .into_iter()
        .enumerate()
        {
            let word = base | t << 16;
            let generic = Instruction::new(form, O::SystemControl { general, control }).unwrap();
            let named = Instruction::new(named_form, named_operands).unwrap();
            assert_eq!(encode_word(&generic, 0), Ok(word));
            assert_eq!(encode_word(&named, 0), Ok(word));
            assert_eq!(decode_word(word, 0).as_ref(), Ok(&named));
            let point = AnalysisPoint::new(0);
            let facts = R5900::semantics(&named, &point).unwrap();
            assert!(facts.location_accesses.contains(&LocationAccess {
                location,
                kind,
                occurrence: Always
            }));
            mismatches[row] += usize::from(R5900::semantics(&generic, &point).unwrap() != facts);
        }
    }
    assert_eq!(mismatches, [0; 4]);
}
