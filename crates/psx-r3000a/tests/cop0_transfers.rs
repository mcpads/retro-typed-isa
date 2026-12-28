//! PSX-SPX CPU Specifications, COP0 register summary and exceptions.
//! Numbers 0..2, 4, 10 trap. Numbers 16..31 are inert transfers,
//! including no destination change on MFC0.
use psx_r3000a::{Instruction as I, Location, PsxR3000A, Register, decode_word, encode_word};
use typed_isa_core::{AccessKind::*, AccessOccurrence::Always, StaticSemantics};

#[test]
fn all_transfer_fields_distinguish_reserved_inert_and_read_only() {
    let mut wrong = [0u32; 5];
    for rd in 0..32 {
        for t in 0..32 {
            let rt = Register::new(t).unwrap();
            for (op, transfer, to_control) in [
                (0x4000_0000, I::Mfc0 { rt, rd }, false),
                (0x4080_0000, I::Mtc0 { rt, rd }, true),
            ] {
                let word = op | u32::from(t) << 16 | u32::from(rd) << 11;
                let typed = encode_word(&transfer, 0);
                let raw = decode_word(word, 0);
                let facts = PsxR3000A::semantics(&transfer, &0);
                if matches!(rd, 0..=2 | 4 | 10) {
                    wrong[0] += u32::from(raw.is_ok());
                    wrong[1] += u32::from(typed.is_ok());
                    wrong[2] += u32::from(facts.is_ok() || transfer.written_gpr().is_some());
                    continue;
                }
                assert_eq!(typed, Ok(word));
                assert_eq!(raw, Ok(transfer.clone()));
                let accesses = facts.unwrap().location_accesses;
                let destination = (!to_control && rd < 16 && t != 0).then_some(rt);
                let writes_gpr = accesses
                    .iter()
                    .any(|a| a.kind == Write && matches!(a.location, Location::Gpr(_)));
                wrong[3] += u32::from(
                    transfer.written_gpr() != destination || writes_gpr != destination.is_some(),
                );
                // CAUSE bits 8 and 9 are writable even though the
                // summary labels the register read-only.
                let expected = if rd >= 16 {
                    None
                } else if !to_control {
                    Some(Read)
                } else if matches!(rd, 3 | 5 | 7 | 9 | 11..=13) {
                    Some(Write)
                } else {
                    None
                };
                let mut seen = None;
                for a in accesses {
                    if let Location::Cop0(control) = a.location {
                        assert_eq!(control.index(), rd);
                        assert_eq!(a.occurrence, Always);
                        assert!(seen.replace(a.kind).is_none());
                    }
                }
                wrong[4] += u32::from(seen != expected);
            }
        }
    }
    assert_eq!(wrong, [0; 5]);
}
