use i386::*;
use typed_isa_core::{ResolvedLabel, TypedIsa};

#[test]
fn resolved_bindings_preserve_names_offsets_and_locations_code16() {
    let origin = CodeLocation::new(8, 0x1000);
    let mut asm = Assembler::new(CodeMode::Code16);
    assert!(asm.assemble(origin).unwrap().resolved_labels().is_empty());
    let instruction = I386Code16::decode_one(&[0x90], &origin)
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
        [0, 1, 6, 0]
    );
    assert_eq!(
        labels
            .iter()
            .map(|label| label.location)
            .collect::<Vec<_>>(),
        [
            CodeLocation::new(8, 0x1000),
            CodeLocation::new(8, 0x1000 + 1),
            CodeLocation::new(8, 0x1000 + 6),
            CodeLocation::new(8, 0x1000)
        ]
    );
    for label in labels {
        assert_eq!(program.label_location(&label.name), Some(label.location));
    }
    assert_eq!(program.label_location("missing"), None);
    assert_eq!(program.bytes().len(), 6);
    assert_eq!(program.instruction_spans()[1].offset, 5);
    let mut duplicate = Assembler::new(CodeMode::Code16);
    duplicate.label("same").label("same");
    assert!(duplicate.assemble(origin).is_err());
}

#[test]
fn resolved_bindings_preserve_names_offsets_and_locations_code32() {
    let origin = CodeLocation::new(8, 0x1000);
    let mut asm = Assembler::new(CodeMode::Code32);
    assert!(asm.assemble(origin).unwrap().resolved_labels().is_empty());
    let instruction = I386Code32::decode_one(&[0x90], &origin)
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
        [0, 1, 6, 0]
    );
    assert_eq!(
        labels
            .iter()
            .map(|label| label.location)
            .collect::<Vec<_>>(),
        [
            CodeLocation::new(8, 0x1000),
            CodeLocation::new(8, 0x1000 + 1),
            CodeLocation::new(8, 0x1000 + 6),
            CodeLocation::new(8, 0x1000)
        ]
    );
    for label in labels {
        assert_eq!(program.label_location(&label.name), Some(label.location));
    }
    assert_eq!(program.label_location("missing"), None);
    assert_eq!(program.bytes().len(), 6);
    assert_eq!(program.instruction_spans()[1].offset, 5);
    let mut duplicate = Assembler::new(CodeMode::Code32);
    duplicate.label("same").label("same");
    assert!(duplicate.assemble(origin).is_err());
}

#[test]
fn direct_targets_require_an_instruction_instead_of_a_defined_end_code16() {
    let origin = CodeLocation::new(8, 0x1000);
    let nop = I386Code16::decode_one(&[0x90], &origin)
        .unwrap()
        .into_instruction();
    for executable in [false, true] {
        let mut asm = Assembler::new(CodeMode::Code16);
        asm.emit(
            I386Code16::decode_one(&[0xeb, 0], &origin)
                .unwrap()
                .into_instruction(),
        );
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
fn direct_targets_require_an_instruction_instead_of_a_defined_end_code32() {
    let origin = CodeLocation::new(8, 0x1000);
    let nop = I386Code32::decode_one(&[0x90], &origin)
        .unwrap()
        .into_instruction();
    for executable in [false, true] {
        let mut asm = Assembler::new(CodeMode::Code32);
        asm.emit(
            I386Code32::decode_one(&[0xeb, 0], &origin)
                .unwrap()
                .into_instruction(),
        );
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
