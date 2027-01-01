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

#[test]
fn checked_placement_allows_the_last_byte_but_never_wraps_the_output() {
    for (mode, last) in [(CodeMode::Code16, 0xffff), (CodeMode::Code32, u32::MAX)] {
        let jump = decode_bytes(&[0xeb, 0], mode).unwrap().into_instruction();
        let at = |offset| CodeLocation::new(8, offset);
        let mut branch = Assembler::new(mode);
        branch.emit(jump);
        // The branch itself can end at the last byte. Its successor is external.
        assert_eq!(branch.assemble(at(last - 1)).unwrap().bytes(), [0xeb, 0]);
        assert!(matches!(
            branch.assemble(at(last)),
            Err(AssemblerError::LocationOverflow { .. })
        ));
        branch.label("data");
        assert!(matches!(
            branch.assemble(at(last - 1)),
            Err(AssemblerError::LocationOverflow { .. })
        ));
        branch.data([0x46]);
        assert!(matches!(
            branch.assemble(at(last - 1)),
            Err(AssemblerError::LocationOverflow { .. })
        ));
        // One byte earlier the target is local, but still declared data.
        assert!(matches!(
            branch.assemble(at(last - 2)),
            Err(AssemblerError::LocalControl(error))
                if error.site.target == at(last) && error.labels == ["data"]
        ));
        let mut data = Assembler::new(mode);
        data.data([1, 2]);
        assert_eq!(data.assemble(at(last - 1)).unwrap().bytes(), [1, 2]);
        assert!(matches!(
            data.assemble(at(last)),
            Err(AssemblerError::LocationOverflow { .. })
        ));
    }
}

#[test]
fn placed_codecs_check_the_consumed_extent_in_the_selected_profile() {
    fn check<P: I386Profile<DecodeError = DecodeError, EncodeError = EncodeError>>(last: u32) {
        let at = CodeLocation::new(8, last);
        let before = CodeLocation::new(8, last - 1);
        let decoded = P::decode_one(&[0xb0, 42, 0x90], &before).unwrap();
        assert_eq!(
            P::encode_one(decoded.instruction(), &before)
                .unwrap()
                .as_slice(),
            [0xb0, 42]
        );
        assert_eq!(
            P::with_decoded(&[0xb0, 42], &at, |_, _| panic!("crossed the segment")).unwrap_err(),
            DecodeError::LocationOverflow {
                location: at,
                mode: P::CODE_MODE
            }
        );
        assert_eq!(
            P::decode_one(&[0xb0, 42], &at).unwrap_err(),
            DecodeError::LocationOverflow {
                location: at,
                mode: P::CODE_MODE
            }
        );
        assert_eq!(
            P::encode_one(decoded.instruction(), &at).unwrap_err(),
            EncodeError::LocationOverflow {
                location: at,
                mode: P::CODE_MODE
            }
        );
        assert_eq!(
            P::decode_one(&[0x90, 0x90], &at)
                .unwrap()
                .source()
                .as_slice(),
            [0x90]
        );
    }
    check::<I386Code16>(0xffff);
    check::<I386Code32>(u32::MAX);

    let high = CodeLocation::new(8, 0x1_0000);
    assert!(I386Code16::decode_one(&[0x90], &high).is_err());
    assert!(I386Code32::decode_one(&[0x90], &high).is_ok());
    assert!(Assembler::new(CodeMode::Code16).assemble(high).is_err());
}

#[test]
fn a_sixteen_bit_jump_in_code32_cannot_wrap_into_local_data() {
    // JMP, 80386 PRM p. 319. At 0xFFFD the three-byte jump plus one
    // targets 1, not 0x10001. Byte 1 belongs to the data allocation.
    let pc = |offset| CodeLocation::new(8, offset);
    let jump = I386Code32::decode_one(&[0x66, 0xeb, 1], &pc(0xfffd))
        .unwrap()
        .into_instruction();
    let mut asm = Assembler::new(CodeMode::Code32);
    asm.data(vec![0])
        .label("data")
        .data(vec![0; 0xfffc])
        .emit(jump);
    let Err(AssemblerError::LocalControl(error)) = asm.assemble(pc(0)) else {
        panic!("wrapped branch must be checked against the local byte at offset 1")
    };
    assert_eq!(
        error.failure,
        typed_isa_core::LocalControlFailure::NotInstruction
    );
    assert_eq!(error.labels, ["data"]);
}

#[test]
fn a_truncated_external_offset_is_not_the_local_byte_after_the_jump() {
    // With this origin the jump lands at offset 3 outside the output.
    // Local placement must not mistake that target for the data at 0x10003.
    let origin = CodeLocation::new(8, 0x10000);
    let jump = I386Code32::decode_one(&[0x66, 0xeb, 0], &origin)
        .unwrap()
        .into_instruction();
    let mut asm = Assembler::new(CodeMode::Code32);
    asm.emit(jump).label("data").data(vec![0]);
    assert!(asm.assemble(origin).is_ok());
}
