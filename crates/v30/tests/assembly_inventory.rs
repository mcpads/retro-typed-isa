use typed_isa_core::{ResolvedLabel, TypedIsa};
use v30::*;

#[test]
fn resolved_bindings_preserve_names_offsets_and_locations() {
    let origin = CodeLocation {
        seg: 0x1234,
        off: 0x1000,
    };
    let mut asm = Assembler::new();
    assert!(asm.assemble(origin).unwrap().resolved_labels().is_empty());
    let instruction = V30::decode_one(&[0x90], &origin)
        .unwrap()
        .into_instruction();
    asm.label("z_entry")
        .label("a_entry")
        .emit(instruction.clone());
    asm.label("body");
    asm.emit(instruction).label("end");
    let program = asm.assemble(origin).unwrap();
    let labels: &[ResolvedLabel<CodeLocation>] = program.resolved_labels();
    assert_eq!(
        labels
            .iter()
            .map(|label| label.name.as_str())
            .collect::<Vec<_>>(),
        ["a_entry", "body", "end", "z_entry"]
    );
    assert_eq!(
        labels.iter().map(|label| label.offset).collect::<Vec<_>>(),
        [0, 1, 2, 0]
    );
    assert_eq!(
        labels
            .iter()
            .map(|label| label.location)
            .collect::<Vec<_>>(),
        [
            CodeLocation {
                seg: 0x1234,
                off: 0x1000
            },
            CodeLocation {
                seg: 0x1234,
                off: 0x1000 + 1
            },
            CodeLocation {
                seg: 0x1234,
                off: 0x1000 + 2
            },
            CodeLocation {
                seg: 0x1234,
                off: 0x1000
            }
        ]
    );
    for label in labels {
        assert_eq!(program.label_location(&label.name), Some(label.location));
    }
    assert_eq!(program.label_location("missing"), None);
    assert_eq!(program.bytes().len(), 2);
    assert_eq!(program.instruction_spans()[1].offset, 1);
    let mut duplicate = Assembler::new();
    duplicate.label("same").label("same");
    assert!(duplicate.assemble(origin).is_err());
}

#[test]
fn direct_targets_require_an_instruction_instead_of_a_defined_end() {
    let origin = CodeLocation {
        seg: 0x1234,
        off: 0x1000,
    };
    let nop = V30::decode_one(&[0x90], &origin)
        .unwrap()
        .into_instruction();
    for executable in [false, true] {
        let mut asm = Assembler::new();
        asm.emit_jump_short("target");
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
fn an_end_label_cannot_wrap_into_the_start_of_a_segment() {
    let origin = CodeLocation {
        seg: 0x1234,
        off: 0xffff,
    };
    let nop = V30::decode_one(&[0x90], &origin)
        .unwrap()
        .into_instruction();
    let mut asm = Assembler::new();
    asm.emit(nop);
    assert!(asm.assemble(origin).is_ok());
    asm.label("end");
    assert!(matches!(
        asm.assemble(origin),
        Err(AssemblerError::Verify(
            ProgramVerificationError::CodeSegmentBoundary { .. }
        ))
    ));
}
