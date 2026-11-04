use arm946e_s::*;
use typed_isa_core::{ResolvedLabel, TypedIsa};

#[test]
fn resolved_bindings_preserve_names_offsets_and_locations_arm() {
    let origin = 4096;
    let mut asm = ArmAssembler::new();
    assert!(asm.assemble(origin).unwrap().resolved_labels().is_empty());
    let instruction = Arm946EsArm::decode_one(&[0, 0, 0xa0, 0xe1], &origin)
        .unwrap()
        .into_instruction();
    asm.label("z_entry").label("a_entry").emit(instruction);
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
    let mut duplicate = ArmAssembler::new();
    duplicate.label("same").label("same");
    assert!(duplicate.assemble(origin).is_err());
}

#[test]
fn resolved_bindings_preserve_names_offsets_and_locations_thumb() {
    let origin = 4096;
    let mut asm = ThumbAssembler::new();
    assert!(asm.assemble(origin).unwrap().resolved_labels().is_empty());
    let instruction = Arm946EsThumb::decode_one(&[0xc0, 0x46], &origin)
        .unwrap()
        .into_instruction();
    asm.label("z_entry").label("a_entry").emit(instruction);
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
        [0, 2, 8, 0]
    );
    assert_eq!(
        labels
            .iter()
            .map(|label| label.location)
            .collect::<Vec<_>>(),
        [4096, 4098, 4104, 4096]
    );
    for label in labels {
        assert_eq!(program.label_location(&label.name), Some(label.location));
    }
    assert_eq!(program.label_location("missing"), None);
    assert_eq!(program.bytes().len(), 8);
    assert_eq!(program.instruction_spans()[1].offset, 6);
    let mut duplicate = ThumbAssembler::new();
    duplicate.label("same").label("same");
    assert!(duplicate.assemble(origin).is_err());
}

#[test]
fn direct_targets_require_an_instruction_instead_of_a_defined_end_arm() {
    let origin = 0x1000;
    let nop = Arm946EsArm::decode_one(&[0, 0, 0xa0, 0xe1], &origin)
        .unwrap()
        .into_instruction();
    for executable in [false, true] {
        let mut asm = ArmAssembler::new();
        asm.branch_to_label(arm7tdmi::Condition::Always, "target");
        asm.label("target");
        if executable {
            asm.emit(nop);
        }
        let result = asm.assemble(origin);
        if executable {
            assert!(result.is_ok(), "{result:?}");
        } else {
            let ArmAssemblerError::LocalControl(error) = result.unwrap_err() else {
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
fn direct_targets_require_an_instruction_instead_of_a_defined_end_thumb() {
    let origin = 0x1000;
    let nop = Arm946EsThumb::decode_one(&[0xc0, 0x46], &origin)
        .unwrap()
        .into_instruction();
    for executable in [false, true] {
        let mut asm = ThumbAssembler::new();
        asm.jump_label("target");
        asm.label("target");
        if executable {
            asm.emit(nop);
        }
        let result = asm.assemble(origin);
        if executable {
            assert!(result.is_ok(), "{result:?}");
        } else {
            let ThumbAssemblerError::LocalControl(error) = result.unwrap_err() else {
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
