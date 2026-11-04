use typed_isa_core::{ResolvedLabel, TypedIsa};
use w65c816::*;

#[test]
fn resolved_bindings_preserve_names_offsets_and_locations() {
    let origin = CodeLocation::new(0x80, 0x8000);
    let mut asm = Assembler::new();
    assert!(
        asm.assemble(origin, CpuMode::NATIVE_M16_X16)
            .unwrap()
            .resolved_labels()
            .is_empty()
    );
    let instruction = W65C816M16X16::decode_one(&[0xea], &origin)
        .unwrap()
        .into_instruction();
    asm.label("z_entry")
        .label("a_entry")
        .emit(instruction.clone());
    asm.label("data").data(vec![0xff; 4]);
    asm.emit(instruction).label("end");
    let program = asm.assemble(origin, CpuMode::NATIVE_M16_X16).unwrap();
    let labels: &[ResolvedLabel<CodeLocation>] = program.resolved_labels();
    assert_eq!(
        labels
            .iter()
            .map(|label| label.name.as_str())
            .collect::<Vec<_>>(),
        ["a_entry", "data", "end", "z_entry"]
    );
    assert_eq!(
        labels.iter().map(|label| label.offset).collect::<Vec<_>>(),
        [0, 1, 6, 0]
    );
    assert_eq!(
        labels
            .iter()
            .map(|label| label.location)
            .collect::<Vec<_>>(),
        [
            CodeLocation::new(0x80, 0x8000),
            CodeLocation::new(0x80, 0x8000 + 1),
            CodeLocation::new(0x80, 0x8000 + 6),
            CodeLocation::new(0x80, 0x8000)
        ]
    );
    for label in labels {
        assert_eq!(program.label_location(&label.name), Some(label.location));
    }
    assert_eq!(program.label_location("missing"), None);
    assert_eq!(program.bytes().len(), 6);
    assert_eq!(program.instruction_spans()[1].offset, 5);
    let mut duplicate = Assembler::new();
    duplicate.label("same").label("same");
    assert!(duplicate.assemble(origin, CpuMode::NATIVE_M16_X16).is_err());
}

#[test]
fn direct_targets_require_an_instruction_instead_of_a_defined_end() {
    let origin = CodeLocation::new(0x80, 0x8000);
    let nop = W65C816M16X16::decode_one(&[0xea], &origin)
        .unwrap()
        .into_instruction();
    for executable in [false, true] {
        let mut asm = Assembler::new();
        asm.emit_label_ref(Mnemonic::Bra, AddressingMode::Relative8, "target");
        asm.label("target");
        if executable {
            asm.emit(nop.clone());
        }
        let result = asm.assemble(origin, CpuMode::NATIVE_M16_X16);
        if executable {
            assert!(result.is_ok(), "{result:?}");
        } else {
            let AssemblerError::LocalControl(error) = result.unwrap_err() else {
                panic!("expected local boundary failure")
            };
            assert_eq!(
                error.failure,
                typed_isa_core::LocalControlFailure::NotInstruction
            );
            assert_eq!(error.labels, ["target"]);
        }
    }
}
