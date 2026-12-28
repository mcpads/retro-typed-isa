//! CPU900H-21, -57, -85 and -166. The assignment PC <- #16
//! selects the first 64 KiB. The current RFP selects data registers.
use tlcs900h::{
    AnalysisPoint, Assembler, AssemblerError, CurrentBank,
    Instruction::Main,
    MainInstruction::{CallDirect16, JumpDirect16},
    Tlcs900H,
};
use typed_isa_core::{ControlAction as A, ControlTarget::Direct, StaticSemantics};

#[test]
fn jp_and_call_replace_pc_even_from_a_different_page() {
    let mut mismatches = 0;
    for bank in [
        CurrentBank::Unknown,
        CurrentBank::Known(0),
        CurrentBank::Known(1),
        CurrentBank::Known(2),
        CurrentBank::Known(3),
    ] {
        for (location, resume) in [
            (0, 3),
            (0xfffe, 0x10001),
            (0xc12345, 0xc12348),
            (0xffffff, 2),
        ] {
            let at = AnalysisPoint {
                location,
                current_bank: bank,
            };
            for addr in [0u16, 1, 0x1248, 0x7fff, 0x8000, 0xffff] {
                let [l, h] = addr.to_le_bytes();
                let target = Direct(AnalysisPoint {
                    location: u32::from(addr),
                    ..at
                });
                for (raw, expected) in [
                    (
                        &[0x1a, l, h][..],
                        A::Transfer {
                            target: target.clone(),
                        },
                    ),
                    (
                        &[0x1c, l, h],
                        A::LinkedTransfer {
                            target,
                            return_site: AnalysisPoint {
                                location: resume,
                                ..at
                            },
                        },
                    ),
                ] {
                    let (_, f) = Tlcs900H::decode_with_semantics(raw, &at).unwrap();
                    mismatches += usize::from(f.control_flow.action != expected);
                    assert!(f.control_flow.fallthrough.is_none());
                    assert!(f.static_references.is_empty());
                }
            }
        }
    }
    assert_eq!(mismatches, 0);
}

#[test]
fn short_absolute_control_cannot_enter_a_local_operand_or_data_byte() {
    let mut missed = 0;
    for branch in [JumpDirect16 as fn(u16) -> _, CallDirect16] {
        let mut valid = Assembler::new();
        valid.emit(Main(branch(0x9000)));
        valid.assemble(0x9000).unwrap();
        for addr in 0x9001..=0x9003 {
            let mut a = Assembler::new();
            a.emit(Main(branch(addr))).data([0]);
            missed += usize::from(!matches!(
                a.assemble(0x9000),
                Err(AssemblerError::LocalControl(_))
            ));
            // With a different origin these targets are external.
            a.assemble(0x129000).unwrap();
        }
    }
    assert_eq!(missed, 0);
}
