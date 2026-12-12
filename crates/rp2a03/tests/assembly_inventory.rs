use rp2a03::*;
use typed_isa_core::{ResolvedLabel, TypedIsa};

#[test]
fn resolved_bindings_preserve_names_offsets_and_locations() {
    let origin = 4096;
    let mut asm = Assembler::new();
    assert!(asm.assemble(origin).unwrap().resolved_labels().is_empty());
    let instruction = Rp2A03::decode_one(&[0xea], &origin)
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
        [0, 1, 6, 0]
    );
    assert_eq!(
        labels
            .iter()
            .map(|label| label.location)
            .collect::<Vec<_>>(),
        [4096, 4097, 4102, 4096]
    );
    for label in labels {
        assert_eq!(program.label_location(&label.name), Some(label.location));
    }
    assert_eq!(program.label_location("missing"), None);
    assert_eq!(program.bytes().len(), 6);
    assert_eq!(program.instruction_spans()[1].offset, 5);
    let mut duplicate = Assembler::new();
    duplicate.label("same").label("same");
    assert!(duplicate.assemble(origin).is_err());
}

#[test]
fn direct_targets_require_an_instruction_instead_of_a_defined_end() {
    let origin = 0x1000;
    let nop = Rp2A03::decode_one(&[0xea], &origin)
        .unwrap()
        .into_instruction();
    for executable in [false, true] {
        let mut asm = Assembler::new();
        asm.emit_label_ref(Mnemonic::Bne, AddressingMode::Relative, "target");
        asm.label("target");
        if executable {
            asm.emit(nop);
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
fn branch_labels_resolve_in_both_directions_across_pc_zero() {
    let mut asm = Assembler::new();
    asm.label("first")
        .emit_label_ref(Mnemonic::Bne, AddressingMode::Relative, "last")
        .data(vec![0; 0xfffc])
        .label("last")
        .emit_label_ref(Mnemonic::Beq, AddressingMode::Relative, "first");
    let program = asm.assemble(0).unwrap();
    assert_eq!(&program.bytes()[..2], &[0xd0, 0xfc]);
    assert_eq!(&program.bytes()[0xfffe..], &[0xf0, 0]);
}
