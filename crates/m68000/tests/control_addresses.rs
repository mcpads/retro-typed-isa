// MC68000UM ch. 1 and §6.3.10. M68000PRM Bcc, BSR, DBcc, JSR and JMP.
// The opcode still determines the encoding when a fetch would fault.
use m68000::{
    AnalysisPoint, Assembler, AssemblerError, CodeLocation, Mc68000, PrivilegeMode, SemanticError,
};
use typed_isa_core::{ControlAction, LocalControlFailure, StaticSemantics, TypedIsa};

#[test]
fn reachable_odd_destinations_cannot_be_normal_entries() {
    let at = AnalysisPoint::new(CodeLocation::new(0x1000), PrivilegeMode::User);
    for (words, target) in [
        (&[0x60ffu16][..], 0x1001), // MC68000 BRA -1, no long displacement
        (&[0x6101], 0x1003),
        (&[0x6600, 0xfffd], 0x0fff),
        (&[0x51c8, 1], 0x1003),
        (&[0x4eba, 0xffff], 0x1001),
        (&[0x4ef8, 0x8001], 0xffff_8001),
        (&[0x4eb9, 0x8000, 1], 0x8000_0001),
    ] {
        let bytes: Vec<_> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
        let ins = Mc68000::decode_one(&bytes, &at.location)
            .unwrap()
            .into_instruction();
        assert_eq!(
            Mc68000::encode_one(&ins, &at.location).unwrap().as_slice(),
            bytes
        );
        let error = SemanticError::UnalignedTarget { target };
        assert_eq!(
            Mc68000::semantics(&ins, &at).unwrap_err(),
            error,
            "{words:04x?}"
        );
        assert!(matches!(
            Assembler::new().emit(ins).assemble(at.location),
            Err(AssemblerError::Semantics(e)) if e == error
        ));
    }
    // DBT never reaches the encoded target. Its odd displacement is harmless.
    let (_, facts) = Mc68000::decode_with_semantics(&[0x50, 0xc8, 0, 1], &at).unwrap();
    assert_eq!(facts.control_flow.action, ControlAction::Continue);
    assert_eq!(
        facts.control_flow.fallthrough.unwrap().location,
        CodeLocation::new(0x1004)
    );
}

#[test]
fn local_aliases_use_bus_bytes_but_report_the_logical_target() {
    for pc in [0x1000u32, 0xabff_fffc] {
        let origin = CodeLocation::new(pc);
        for offset in [0, 2, 4, 6, 8] {
            let target = ((pc + offset) & 0x00ff_ffff) | 0x0100_0000;
            let bytes = [&[0x4e, 0xb9][..], &target.to_be_bytes()].concat();
            let ins = Mc68000::decode_one(&bytes, &origin)
                .unwrap()
                .into_instruction();
            let mut asm = Assembler::new();
            asm.label("start").emit(ins).label("end");
            let result = asm.assemble(origin);
            if matches!(offset, 0 | 8) {
                assert_eq!(result.unwrap().bytes, bytes);
            } else {
                let AssemblerError::LocalControl(err) = result.unwrap_err() else {
                    panic!("expected local control diagnostic")
                };
                assert_eq!(err.site.target, CodeLocation::new(target));
                assert_eq!(err.failure, LocalControlFailure::NotInstruction);
                if offset == 6 {
                    assert_eq!(err.labels, ["end"]);
                } else {
                    assert!(err.labels.is_empty());
                }
            }
        }
    }
}
