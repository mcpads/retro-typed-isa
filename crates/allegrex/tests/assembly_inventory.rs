use allegrex::*;
use typed_isa_core::{ResolvedLabel, TypedIsa};

#[test]
fn resolved_bindings_preserve_names_offsets_and_locations() {
    let origin = 4096;
    let mut asm = Assembler::new();
    assert!(asm.assemble(origin).unwrap().resolved_labels().is_empty());
    let instruction = Allegrex::decode_one(&[0, 0, 0, 0], &origin)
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
fn direct_targets_require_an_instruction_instead_of_a_defined_end() {
    let origin = 0x1000;
    let nop = Allegrex::decode_one(&[0, 0, 0, 0], &origin)
        .unwrap()
        .into_instruction();
    for executable in [false, true] {
        let mut asm = Assembler::new();
        asm.jump_to_label(false, "target").emit(nop.clone());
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
fn control_checks_do_not_require_unrelated_vfpu_storage_context() {
    // Sony VFPU vmmul.p and vabs.p have restrictions on consumed prefixes.
    // Assembly does not assert prefix state or certify those storage effects.
    let mut asm = Assembler::new();
    asm.emit(decode_word(0xf008_2480, 0x1000).unwrap())
        .emit(decode_word(0xd001_0080, 0x1004).unwrap());
    assert_eq!(
        asm.assemble(0x1000).unwrap().bytes(),
        [0x80, 0x24, 0x08, 0xf0, 0x80, 0, 1, 0xd0]
    );
}
