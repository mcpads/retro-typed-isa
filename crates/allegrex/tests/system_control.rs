//! YAPSPD §4.3.1 applies to MFC0/MTC0, not the separate CFC0/CTC0
//! register file. Keep every bit pattern; only assert storage facts
//! for selectors with a documented transfer direction.
use allegrex::{
    Allegrex, AnalysisPoint, GeneralRegister, Instruction, Location, SystemControlRegister,
    VfpuPrefixState, decode_word, encode_word,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
    StaticSemantics,
};

#[test]
fn status_transfers_require_a_documented_register() {
    let mut wrong = [0u32; 3];
    for rd in 0..32u8 {
        let control = SystemControlRegister::new(rd).unwrap();
        for t in 0..32u8 {
            let general = GeneralRegister::new(t).unwrap();
            for (op, to_control) in [(0x4000_0000, false), (0x4080_0000, true)] {
                let word = op | u32::from(t) << 16 | u32::from(rd) << 11;
                let transfer = Instruction::SystemControlTransfer {
                    general,
                    control,
                    to_control,
                };
                assert_eq!(decode_word(word, 0), Ok(transfer.clone()));
                assert_eq!(encode_word(&transfer, 0), Ok(word));
                let facts = Allegrex::semantics(
                    &transfer,
                    &AnalysisPoint::new(0, VfpuPrefixState::inactive()),
                );
                let writable = match rd {
                    8 | 15 | 21 | 22 => false,
                    9 | 11..=14 | 16 | 25 | 28..=30 => true,
                    0..=6 | 10 | 20 => {
                        wrong[0] += u32::from(
                            !matches!(facts,Err(allegrex::SemanticError::UnspecifiedSystemControl{register}) if register==control),
                        ); // TLB-related, unavailable
                        continue;
                    }
                    _ => {
                        wrong[1] += u32::from(
                            !matches!(facts,Err(allegrex::SemanticError::UnspecifiedSystemControl{register}) if register==control),
                        ); // ? or unspecified
                        continue;
                    }
                };
                let mut actual = None;
                for a in facts.unwrap().location_accesses {
                    if a.location == Location::SystemControl(control) {
                        assert_eq!(a.occurrence, Always);
                        assert!(actual.replace(a.kind).is_none());
                    }
                }
                let expected = if !to_control {
                    Some(Read)
                } else {
                    writable.then_some(Write)
                };
                wrong[2] += u32::from(actual != expected);
            }
        }
    }
    assert_eq!(wrong, [0; 3]);
}
