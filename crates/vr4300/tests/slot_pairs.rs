//! VR43xx User's Manual, Jump and Branch Instructions and ERET.
use typed_isa_core::{FlowGraph, StaticSemantics};
use vr4300::{AnalysisPoint, Assembler, StatusFr, Vr4300Fr0, Vr4300Fr1, decode_word, encode_word};

#[test]
fn branch_identity_survives_predicate_folding_in_both_fr_profiles() {
    let pc = 0x1000;
    for fr in [StatusFr::Zero, StatusFr::One] {
        for (next, valid) in [
            (0x5421_0004, false), // BNEL r1,r1 is still a branch
            (0x0432_0004, false), // BLTZALL r1
            (0x4503_0004, false), // BC1TL
            (0x4200_0018, false), // ERET
            (0x0000_000f, true),  // SYNC is outside the VR prohibition
        ] {
            let a = decode_word(0x1022_0008, pc, fr).unwrap();
            let b = decode_word(next, pc + 4, fr).unwrap();
            assert_eq!(encode_word(&b, pc + 4, fr).unwrap(), next);
            let program = Assembler::new()
                .emit(a)
                .emit(b)
                .assemble(pc, fr);
            let code = [(pc + 4, b), (pc, a)];
            let at = AnalysisPoint::new(pc);
            let graph_ok = match fr {
                StatusFr::Zero => {
                    Vr4300Fr0::semantics(&code[0].1, &AnalysisPoint::new(pc + 4)).unwrap();
                    FlowGraph::<Vr4300Fr0>::propagate_with_slots(&code, at, |_, _| true).is_ok()
                }
                StatusFr::One => {
                    Vr4300Fr1::semantics(&code[0].1, &AnalysisPoint::new(pc + 4)).unwrap();
                    FlowGraph::<Vr4300Fr1>::propagate_with_slots(&code, at, |_, _| true).is_ok()
                }
            };
            assert_eq!(
                (program.is_ok(), graph_ok),
                (valid, valid),
                "{fr:?} {next:08x}"
            );
        }
    }
}
