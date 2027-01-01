//! PSX-SPX CPU Specifications, COP0 register summary and exceptions.
//! Numbers 0..2, 4, 10 trap. Numbers 16..31 are inert transfers,
//! including no destination change on MFC0.
use psx_r3000a::{
    Cop0Register, Instruction as I, Location, PsxR3000A, Register, decode_word, encode_word,
};
use typed_isa_core::{AccessKind::Write, AccessOccurrence::Always, FlowGraph, StaticSemantics};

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
                // MTC0 replaces only CAUSE.Sw. A whole-CAUSE output
                // also depends on the incoming read-only fields.
                let expected = [
                    (!to_control && rd < 16) || (to_control && rd == 13),
                    to_control && matches!(rd, 3 | 5 | 7 | 9 | 11..=13),
                ];
                let mut seen = [false; 2];
                for a in accesses {
                    if let Location::Cop0(control) = a.location {
                        assert_eq!(control.index(), rd);
                        assert_eq!(a.occurrence, Always);
                        let bit = &mut seen[usize::from(a.kind == Write)];
                        assert!(!*bit);
                        *bit = true;
                    }
                }
                wrong[4] += u32::from(seen != expected);
            }
        }
    }
    assert_eq!(wrong, [0; 5]);
}

#[test]
fn mtc0_cause_does_not_kill_the_previous_exception_code() {
    let pc = 0xbfc0_0180;
    // MTC0 $zero,$13 clears Sw, but a handler can still read ExcCode.
    let instruction = decode_word(0x4080_6800, pc).unwrap();
    let graph = FlowGraph::<PsxR3000A>::propagate(&[(pc, instruction)], pc).unwrap();
    let cause = Location::Cop0(Cop0Register::CAUSE);
    assert_eq!(graph.live_in(&cause, |_| true), [true]);
}

#[test]
fn software_interrupt_bits_survive_explicit_exception_entry() {
    let cause = Location::Cop0(Cop0Register::CAUSE);
    for trap in [I::Syscall { code: 0 }, I::Break { code: 0 }] {
        let facts = PsxR3000A::semantics(&trap, &0).unwrap();
        assert!(facts.may_read::<PsxR3000A>(&cause), "{trap:?}");
        assert!(facts.may_write::<PsxR3000A>(&cause), "{trap:?}");
    }
}
