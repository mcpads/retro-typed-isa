use powerpc_gekko_750cl::*;
use typed_isa_core::{ResolvedLabel, TypedIsa};

#[test]
fn resolved_bindings_preserve_names_offsets_and_locations_750cl() {
    let origin = 4096;
    let mut asm = Assembler::new();
    assert!(asm.assemble(origin).unwrap().resolved_labels().is_empty());
    let instruction = PowerPc750Cl::decode_one(&[0x60, 0, 0, 0], &origin)
        .unwrap()
        .into_instruction();
    asm.label("z_entry")
        .label("a_entry")
        .emit(instruction.clone());
    asm.label("data").data(vec![0xff; 4]);
    asm.emit(instruction).label("end");
    let program = asm.assemble(origin).unwrap();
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
        [0, 4, 12, 0]
    );
    assert_eq!(
        labels
            .iter()
            .map(|label| label.location)
            .collect::<Vec<_>>(),
        [4096, 4100, 4108, 4096]
    );
    for label in labels {
        assert_eq!(program.label_location(&label.name), Some(label.location));
    }
    assert_eq!(program.label_location("missing"), None);
    assert_eq!(program.bytes().len(), 12);
    assert_eq!(program.instruction_spans()[1].offset, 8);
    let mut duplicate = Assembler::new();
    duplicate.label("same").label("same");
    assert!(duplicate.assemble(origin).is_err());
}

#[test]
fn resolved_bindings_preserve_names_offsets_and_locations_gekko() {
    let origin = 4096;
    let mut asm = GekkoAssembler::new();
    assert!(asm.assemble(origin).unwrap().resolved_labels().is_empty());
    let instruction = PowerPcGekko::decode_one(&[0x60, 0, 0, 0], &origin)
        .unwrap()
        .into_instruction();
    asm.label("z_entry")
        .label("a_entry")
        .emit(instruction.clone());
    asm.label("data").data(vec![0xff; 4]);
    asm.emit(instruction).label("end");
    let program = asm.assemble(origin).unwrap();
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
        [0, 4, 12, 0]
    );
    assert_eq!(
        labels
            .iter()
            .map(|label| label.location)
            .collect::<Vec<_>>(),
        [4096, 4100, 4108, 4096]
    );
    for label in labels {
        assert_eq!(program.label_location(&label.name), Some(label.location));
    }
    assert_eq!(program.label_location("missing"), None);
    assert_eq!(program.bytes().len(), 12);
    assert_eq!(program.instruction_spans()[1].offset, 8);
    let mut duplicate = GekkoAssembler::new();
    duplicate.label("same").label("same");
    assert!(duplicate.assemble(origin).is_err());
}

#[test]
fn direct_targets_require_an_instruction_instead_of_a_defined_end_750cl() {
    let origin = 0x1000;
    let nop = PowerPc750Cl::decode_one(&[0x60, 0, 0, 0], &origin)
        .unwrap()
        .into_instruction();
    for executable in [false, true] {
        let mut asm = Assembler::new();
        asm.branch_to_label(false, "target");
        asm.label("target");
        if executable {
            asm.emit(nop.clone());
        }
        let result = asm.assemble(origin);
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

#[test]
fn direct_targets_require_an_instruction_instead_of_a_defined_end_gekko() {
    let origin = 0x1000;
    let nop = PowerPcGekko::decode_one(&[0x60, 0, 0, 0], &origin)
        .unwrap()
        .into_instruction();
    for executable in [false, true] {
        let mut asm = GekkoAssembler::new();
        asm.branch_to_label(false, "target");
        asm.label("target");
        if executable {
            asm.emit(nop.clone());
        }
        let result = asm.assemble(origin);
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
