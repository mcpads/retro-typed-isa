//! WDC W65C816S datasheet, Table 5-5 and sections 7.8.3/7.10:
//! REP/SEP set selected M/X bits in native mode, without changing E.
//! https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf
use typed_isa_core::{EntryModeError, EntryModeFailure as Failure, LocalControlFailure};
use w65c816::{
    AddressingMode as A, Assembler, AssemblerError, CodeLocation, CpuMode, Instruction,
    Mnemonic as M, Operand as O, decode_bytes,
};

const ORIGIN: CodeLocation = CodeLocation::new(0x80, 0x8000);
const M8: CpuMode = CpuMode::NATIVE_M8_X16;
const M16: CpuMode = CpuMode::NATIVE_M16_X16;
const NATIVE: [CpuMode; 4] = [CpuMode::NATIVE_M8_X8, M8, CpuMode::NATIVE_M16_X8, M16];

fn nop() -> Instruction {
    Instruction::new(M::Nop, A::Implied, O::None)
}
fn status(mnemonic: M, mask: u8) -> Instruction {
    Instruction::new(mnemonic, A::ImmediateByte, O::Byte(mask))
}
fn failure(asm: &Assembler, initial: CpuMode) -> EntryModeError<CodeLocation, CpuMode> {
    let AssemblerError::EntryMode(error) = asm.assemble(ORIGIN, initial).unwrap_err() else {
        panic!("expected an entry declaration failure")
    };
    *error
}

#[test]
fn mixed_direct_edges_and_fallthrough_keep_the_exact_bytes() {
    for numeric in [false, true] {
        let mut asm = Assembler::new();
        if numeric {
            asm.emit(Instruction::new(M::Beq, A::Relative8, O::Relative8(4)));
        } else {
            asm.emit_label_ref(M::Beq, A::Relative8, "alias");
        }
        asm.emit(status(M::Rep, 0x20))
            .emit_label_ref(M::Beq, A::Relative8, "tail")
            .label("tail")
            .label("alias")
            .emit(status(M::Sep, 0x20))
            .label("body")
            .emit(Instruction::new(M::Lda, A::Immediate, O::Byte(0x12)));
        assert!(matches!(
            asm.assemble(ORIGIN, M8),
            Err(AssemblerError::LocalControl(_))
        ));
        asm.declare_entry_modes("tail", [M8, M16, M8], "body");
        let program = asm.assemble(ORIGIN, M8).unwrap();
        assert_eq!(
            program.bytes(),
            [0xf0, 4, 0xc2, 0x20, 0xf0, 0, 0xe2, 0x20, 0xa9, 0x12]
        );
        let entries = program.entry_modes();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].entry, CodeLocation::new(0x80, 0x8006));
        assert_eq!(entries[0].settled, CodeLocation::new(0x80, 0x8008));
        assert_eq!(entries[0].modes, [M8, M16]);
        assert_eq!(entries[0].settled_mode, M8);
    }
}

#[test]
fn jumps_and_calls_share_entry_admission() {
    for (mnemonic, addressing) in [
        (M::Jmp, A::Absolute),
        (M::Jml, A::AbsoluteLong),
        (M::Jsr, A::Absolute),
        (M::Jsl, A::AbsoluteLong),
    ] {
        let mut asm = Assembler::new();
        asm.emit_label_ref(mnemonic, addressing, "entry")
            .assume_mode(M8)
            .label("entry")
            .emit(status(M::Rep, 0x20))
            .label("body")
            .emit(nop())
            .declare_entry_modes("entry", [M8, M16], "body");
        assert!(asm.assemble(ORIGIN, M16).is_ok());
    }
}

#[test]
fn all_declared_native_modes_settle_m_and_x_without_incoming_edges() {
    for (mnemonic, settled, bytes) in [
        (M::Rep, M16, [0xc2, 0x30, 0xea]),
        (M::Sep, CpuMode::NATIVE_M8_X8, [0xe2, 0x30, 0xea]),
    ] {
        let mut asm = Assembler::new();
        asm.label("entry")
            .emit(status(mnemonic, 0x30))
            .label("body")
            .emit(nop())
            .declare_entry_modes("entry", NATIVE, "body");
        let program = asm.assemble(ORIGIN, M16).unwrap();
        assert_eq!(program.bytes(), bytes);
        assert_eq!(program.entry_modes()[0].settled_mode, settled);
    }
}

#[test]
fn prefixes_may_use_only_the_width_that_already_agrees() {
    let mut asm = Assembler::new();
    asm.label("entry")
        .emit(Instruction::new(M::Ldx, A::Immediate, O::Word(0x1234)))
        .emit(status(M::Sep, 0x20))
        .label("body")
        .emit(nop())
        .declare_entry_modes("entry", [M8, M16], "body");
    assert_eq!(
        asm.assemble(ORIGIN, M16).unwrap().bytes(),
        [0xa2, 0x34, 0x12, 0xe2, 0x20, 0xea]
    );

    let mut asm = Assembler::new();
    asm.label("entry")
        .emit(Instruction::new(M::Lda, A::Immediate, O::Byte(0x12)))
        .emit(status(M::Rep, 0x10))
        .label("body")
        .emit(nop())
        .declare_entry_modes("entry", [CpuMode::NATIVE_M8_X8, M8], "body");
    assert_eq!(
        asm.assemble(ORIGIN, M8).unwrap().bytes(),
        [0xa9, 0x12, 0xc2, 0x10, 0xea]
    );
}

#[test]
fn an_unused_admitted_mode_cannot_change_immediate_extent() {
    let mut asm = Assembler::new();
    asm.label("entry")
        .emit(nop())
        .emit(Instruction::new(M::Lda, A::Immediate, O::Byte(0x12)))
        .emit(status(M::Sep, 0x20))
        .label("body")
        .emit(nop())
        .declare_entry_modes("entry", [M8, M16], "body");
    let error = failure(&asm, M8);
    assert_eq!(error.entry, ORIGIN);
    assert_eq!(error.at, CodeLocation::new(0x80, 0x8001));
    assert_eq!(error.mode, Some(M16));
    assert_eq!(error.failure, Failure::EncodingMismatch);
}

#[test]
fn equal_encodings_do_not_admit_different_memory_or_index_access_widths() {
    for (instruction, initial, modes) in [
        (
            Instruction::new(M::Lda, A::Absolute, O::Word(0x2000)),
            M8,
            [M8, M16],
        ),
        (
            Instruction::new(M::Lda, A::AbsoluteX, O::Word(0x2000)),
            M8,
            [M8, CpuMode::NATIVE_M8_X8],
        ),
    ] {
        let mut asm = Assembler::new();
        asm.label("entry")
            .emit(instruction)
            .emit(status(M::Rep, 0x30))
            .label("body")
            .emit(nop())
            .declare_entry_modes("entry", modes, "body");
        assert_eq!(failure(&asm, initial).failure, Failure::EffectsMismatch);
    }
}

#[test]
fn assumptions_and_partial_masks_cannot_fake_settlement() {
    for normalize in [false, true] {
        let mut asm = Assembler::new();
        asm.label("entry");
        if normalize {
            asm.emit(status(M::Rep, 0x20));
        } else {
            asm.emit(nop());
        }
        asm.assume_mode(M16)
            .label("body")
            .emit(nop())
            .declare_entry_modes("entry", [CpuMode::NATIVE_M8_X8], "body");
        assert_eq!(
            failure(&asm, CpuMode::NATIVE_M8_X8).failure,
            Failure::StateMismatch {
                arrival: if normalize {
                    CpuMode::NATIVE_M16_X8
                } else {
                    CpuMode::NATIVE_M8_X8
                },
                required: M16,
            }
        );
    }
}

#[test]
fn unknown_mode_changes_cannot_be_repaired_by_an_assumption() {
    for mnemonic in [M::Plp, M::Xce] {
        let mut asm = Assembler::new();
        asm.label("entry")
            .emit(Instruction::new(mnemonic, A::Implied, O::None))
            .assume_mode(M8)
            .emit(status(M::Sep, 0x20))
            .label("body")
            .emit(nop())
            .declare_entry_modes("entry", [M8, M16], "body");
        assert_eq!(failure(&asm, M8).failure, Failure::UnavailableState);
    }
}

#[test]
fn control_and_boundaries_are_refused_before_the_declared_settlement_point() {
    for bytes in [
        &[0x80, 0][..],
        &[0x20, 0, 0x90],
        &[0x60],
        &[0x6c, 0, 0x20],
        &[0xcb],
        &[0xdb],
        &[0x00, 0],
    ] {
        let mut asm = Assembler::new();
        asm.label("entry")
            .emit(decode_bytes(bytes, M8.widths()).unwrap().instruction)
            .label("body")
            .emit(nop())
            .declare_entry_modes("entry", [M8], "body");
        // Even an already-matching mode must validate the entire declared interval.
        assert_eq!(
            failure(&asm, M8).failure,
            Failure::UnsupportedControl,
            "{bytes:02x?}"
        );
    }
}

#[test]
fn e_remains_distinct_and_emulation_rep_does_not_clear_widths() {
    let mut asm = Assembler::new();
    asm.label("entry")
        .emit(nop())
        .label("body")
        .emit(nop())
        .declare_entry_modes("entry", [CpuMode::NATIVE_M8_X8, CpuMode::Emulation], "body");
    assert_eq!(
        failure(&asm, CpuMode::NATIVE_M8_X8).failure,
        Failure::StateMismatch {
            arrival: CpuMode::Emulation,
            required: CpuMode::NATIVE_M8_X8,
        }
    );
    let mut asm = Assembler::new();
    asm.label("entry")
        .emit(status(M::Rep, 0x30))
        .label("body")
        .emit(nop())
        .declare_entry_modes("entry", [CpuMode::Emulation], "body");
    let program = asm.assemble(ORIGIN, CpuMode::Emulation).unwrap();
    assert_eq!(program.entry_modes()[0].settled_mode, CpuMode::Emulation);
    assert_eq!(program.bytes(), [0xc2, 0x30, 0xea]);
}

#[test]
fn even_the_lowering_mode_must_be_explicitly_admitted_for_a_direct_arrival() {
    for numeric in [false, true] {
        let mut asm = Assembler::new();
        if numeric {
            asm.emit(Instruction::new(M::Jsr, A::Absolute, O::Word(0x8003)));
        } else {
            asm.emit_label_ref(M::Jsr, A::Absolute, "alias");
        }
        asm.label("entry")
            .label("alias")
            .emit(status(M::Sep, 0x20))
            .label("body")
            .emit(nop())
            .declare_entry_modes("entry", [M8], "body");
        let AssemblerError::LocalControl(error) = asm.assemble(ORIGIN, M16).unwrap_err() else {
            panic!()
        };
        assert_eq!(error.labels, ["alias", "entry"]);
        assert_eq!(
            error.failure,
            LocalControlFailure::UnadmittedState {
                arrival: M16,
                admitted: vec![M8]
            }
        );
    }
}

#[test]
fn entering_the_middle_does_not_inherit_the_prologues_admitted_modes() {
    let mut asm = Assembler::new();
    asm.emit_label_ref(M::Bra, A::Relative8, "middle")
        .assume_mode(M16)
        .label("entry")
        .emit(nop())
        .label("middle")
        .emit(status(M::Sep, 0x20))
        .label("body")
        .emit(nop())
        .declare_entry_modes("entry", [M8, M16], "body");
    let AssemblerError::LocalControl(error) = asm.assemble(ORIGIN, M8).unwrap_err() else {
        panic!()
    };
    assert_eq!(
        error.failure,
        LocalControlFailure::StateMismatch {
            arrival: M8,
            required: M16
        }
    );
}

#[test]
fn declaration_endpoints_and_the_entire_interval_must_be_instructions() {
    for gap_before_instruction in [false, true] {
        let mut asm = Assembler::new();
        asm.label("entry").emit(nop()).data(vec![0xea]);
        if gap_before_instruction {
            asm.emit(nop());
        }
        asm.label("body")
            .emit(nop())
            .declare_entry_modes("entry", [M8], "body");
        let error = failure(&asm, M8);
        assert_eq!(error.at, CodeLocation::new(0x80, 0x8001));
        assert_eq!(error.failure, Failure::NotInstruction);
    }
    for data_entry in [false, true] {
        let mut asm = Assembler::new();
        asm.label("entry");
        if data_entry {
            asm.data(vec![0xea]);
        } else {
            asm.emit(nop());
        }
        asm.label("end").declare_entry_modes("entry", [M8], "end");
        assert_eq!(failure(&asm, M8).failure, Failure::NotInstruction);
    }
}

#[test]
fn malformed_declarations_fail_without_any_incoming_edge() {
    let mut base = Assembler::new();
    base.label("entry")
        .label("alias")
        .emit(nop())
        .label("body")
        .emit(nop());
    let mut empty = base.clone();
    empty.declare_entry_modes("entry", [], "body");
    assert_eq!(failure(&empty, M8).failure, Failure::EmptyModes);
    let mut duplicate = base.clone();
    duplicate
        .declare_entry_modes("entry", [M8], "body")
        .declare_entry_modes("alias", [M8], "body");
    assert_eq!(failure(&duplicate, M8).failure, Failure::DuplicateEntry);
    let mut reverse = base.clone();
    reverse.declare_entry_modes("body", [M8], "entry");
    assert_eq!(failure(&reverse, M8).failure, Failure::InvalidRange);
    for (entry, settled) in [("missing", "body"), ("entry", "missing")] {
        let mut undefined = base.clone();
        undefined.declare_entry_modes(entry, [M8], settled);
        assert!(matches!(
            undefined.assemble(ORIGIN, M8),
            Err(AssemblerError::UndefinedLabel(_))
        ));
    }
    assert!(base.assemble(ORIGIN, M8).unwrap().entry_modes().is_empty());
}

#[test]
fn zero_length_prologues_require_the_body_mode_and_records_are_in_address_order() {
    let mut asm = Assembler::new();
    asm.label("first")
        .emit(nop())
        .label("second")
        .emit(nop())
        .declare_entry_modes("second", [M8], "second")
        .declare_entry_modes("first", [M8], "first");
    let program = asm.assemble(ORIGIN, M8).unwrap();
    assert_eq!(program.entry_modes()[0].entry, ORIGIN);
    assert_eq!(
        program.entry_modes()[1].entry,
        CodeLocation::new(0x80, 0x8001)
    );
    let mut bad = Assembler::new();
    bad.label("entry")
        .emit(nop())
        .declare_entry_modes("entry", [M16], "entry");
    assert_eq!(
        failure(&bad, M8).failure,
        Failure::StateMismatch {
            arrival: M16,
            required: M8
        }
    );
}

#[test]
fn the_body_is_not_part_of_the_prologue_even_at_the_final_bank_byte() {
    let mut asm = Assembler::new();
    asm.label("entry")
        .emit(status(M::Sep, 0x20))
        .label("body")
        .emit(Instruction::new(M::Rtl, A::Implied, O::None))
        .declare_entry_modes("entry", [M8, M16], "body");
    let program = asm.assemble(CodeLocation::new(0x80, 0xfffd), M16).unwrap();
    assert_eq!(program.bytes(), [0xe2, 0x20, 0x6b]);
}
