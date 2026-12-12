//! WDC W65C816S datasheet, Table 5-5 and sections 2.8/7.10:
//! direct transfers preserve E/M/X; declared entry state must agree. Sections 3.4
//! and 3.5.20-21 define bank-preserving PC progression and relative targets.
use typed_isa_core::{DirectControlKind, LocalControlFailure};
use w65c816::{
    AddressingMode as A, Assembler, AssemblerError, CodeLocation, CpuMode, Instruction,
    Mnemonic as M, Operand as O,
};

const ORIGIN: CodeLocation = CodeLocation::new(0x80, 0x8000);
const MODES: [CpuMode; 5] = [
    CpuMode::Emulation,
    CpuMode::NATIVE_M8_X8,
    CpuMode::NATIVE_M8_X16,
    CpuMode::NATIVE_M16_X8,
    CpuMode::NATIVE_M16_X16,
];

fn nop() -> Instruction {
    Instruction::new(M::Nop, A::Implied, O::None)
}

// The manual's direct forms, with their fixed instruction lengths.
fn forms() -> Vec<(M, A, usize)> {
    let mut forms = [
        M::Bcc,
        M::Bcs,
        M::Beq,
        M::Bmi,
        M::Bne,
        M::Bpl,
        M::Bvc,
        M::Bvs,
        M::Bra,
    ]
    .into_iter()
    .map(|m| (m, A::Relative8, 2))
    .collect::<Vec<_>>();
    forms.extend([
        (M::Brl, A::Relative16, 3),
        (M::Jmp, A::Absolute, 3),
        (M::Jml, A::AbsoluteLong, 4),
        (M::Jsr, A::Absolute, 3),
        (M::Jsl, A::AbsoluteLong, 4),
    ]);
    forms
}

#[test]
fn every_direct_form_checks_full_entry_mode_with_labels_and_numeric_operands() {
    for (mnemonic, addressing, len) in forms() {
        for source in MODES {
            for required in MODES {
                for symbolic in [false, true] {
                    let mut asm = Assembler::new();
                    if symbolic {
                        asm.emit_label_ref(mnemonic, addressing, "entry");
                    } else {
                        let operand = match addressing {
                            A::Relative8 => O::Relative8(0),
                            A::Relative16 => O::Relative16(0),
                            A::Absolute => O::Word(0x8000 + len as u16),
                            A::AbsoluteLong => O::Long(0x808000 + len as u32),
                            _ => unreachable!(),
                        };
                        asm.emit(Instruction::new(mnemonic, addressing, operand));
                    }
                    // State belongs to the reached instruction, including when a label precedes the assumption.
                    asm.label("entry").assume_mode(required).emit(nop());
                    let result = asm.assemble(ORIGIN, source);
                    if source == required {
                        assert!(result.is_ok(), "{mnemonic:?}: {result:?}");
                    } else {
                        let AssemblerError::LocalControl(error) = result.unwrap_err() else {
                            panic!("expected entry mismatch")
                        };
                        assert_eq!(error.site.source, ORIGIN);
                        assert_eq!(
                            error.site.target,
                            CodeLocation::new(0x80, 0x8000 + len as u16)
                        );
                        assert_eq!(error.labels, ["entry"]);
                        assert_eq!(
                            error.failure,
                            LocalControlFailure::StateMismatch {
                                arrival: source,
                                required
                            }
                        );
                        assert_eq!(
                            error.site.kind,
                            if matches!(mnemonic, M::Jsr | M::Jsl) {
                                DirectControlKind::LinkedTransfer
                            } else {
                                DirectControlKind::Transfer
                            }
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn backward_edges_and_multiple_predecessors_cannot_hide_a_mismatch() {
    for source in MODES {
        for required in MODES {
            let mut asm = Assembler::new();
            asm.label("entry")
                .emit(nop())
                .assume_mode(source)
                .emit_label_ref(M::Bne, A::Relative8, "entry");
            assert_eq!(asm.assemble(ORIGIN, required).is_ok(), source == required);
        }
    }
    let mut asm = Assembler::new();
    asm.emit_label_ref(M::Beq, A::Relative8, "entry")
        .emit(Instruction::new(M::Sep, A::ImmediateByte, O::Byte(0x20)))
        .emit_label_ref(M::Bne, A::Relative8, "entry")
        .label("entry")
        .emit(Instruction::new(M::Cmp, A::Immediate, O::Byte(0x12)));
    assert!(matches!(
        asm.assemble(ORIGIN, CpuMode::NATIVE_M16_X16),
        Err(AssemblerError::LocalControl(_))
    ));
}

#[test]
fn branch_skipping_sep_is_refused_but_matching_rep_sep_sequences_keep_their_bytes() {
    let mut asm = Assembler::new();
    asm.emit_label_ref(M::Beq, A::Relative8, "entry")
        .emit(Instruction::new(M::Sep, A::ImmediateByte, O::Byte(0x20)))
        .label("entry")
        .emit(Instruction::new(M::Cmp, A::Immediate, O::Byte(0x12)));
    let AssemblerError::LocalControl(error) =
        asm.assemble(ORIGIN, CpuMode::NATIVE_M16_X16).unwrap_err()
    else {
        panic!()
    };
    assert_eq!(error.site.target, CodeLocation::new(0x80, 0x8004));
    let mut good = Assembler::new();
    good.emit(Instruction::new(M::Rep, A::ImmediateByte, O::Byte(0x30)))
        .emit(Instruction::new(M::Sep, A::ImmediateByte, O::Byte(0x20)))
        .label("loop")
        .emit(Instruction::new(M::Cmp, A::Immediate, O::Byte(0x12)))
        .emit_label_ref(M::Bne, A::Relative8, "loop");
    assert_eq!(
        good.assemble(ORIGIN, CpuMode::NATIVE_M8_X8)
            .unwrap()
            .bytes(),
        [0xc2, 0x30, 0xe2, 0x20, 0xc9, 0x12, 0xd0, 0xfc]
    );
}

#[test]
fn local_data_instruction_interiors_and_defined_ends_are_not_entries() {
    for data in [false, true] {
        let mut asm = Assembler::new();
        asm.emit_label_ref(M::Bra, A::Relative8, "target")
            .label("target");
        if data {
            asm.data(vec![0xea]);
        }
        let AssemblerError::LocalControl(error) =
            asm.assemble(ORIGIN, CpuMode::NATIVE_M8_X8).unwrap_err()
        else {
            panic!()
        };
        assert_eq!(error.failure, LocalControlFailure::NotInstruction);
    }
    let mut asm = Assembler::new();
    asm.emit(Instruction::new(M::Jmp, A::Absolute, O::Word(0x8001)));
    let AssemblerError::LocalControl(error) =
        asm.assemble(ORIGIN, CpuMode::NATIVE_M8_X8).unwrap_err()
    else {
        panic!()
    };
    assert_eq!(error.failure, LocalControlFailure::NotInstruction);
    assert!(error.labels.is_empty());
}

#[test]
fn data_references_indirect_pointers_and_external_targets_remain_valid() {
    for (mnemonic, addressing) in [
        (M::Lda, A::Absolute),
        (M::Per, A::Relative16),
        (M::Jmp, A::AbsoluteIndirect),
    ] {
        let mut asm = Assembler::new();
        asm.emit_label_ref(mnemonic, addressing, "data")
            .label("data")
            .data(vec![0, 0]);
        assert!(asm.assemble(ORIGIN, CpuMode::NATIVE_M16_X16).is_ok());
    }
    let mut asm = Assembler::new();
    asm.emit(Instruction::new(M::Jsl, A::AbsoluteLong, O::Long(0x018000)));
    assert!(asm.assemble(ORIGIN, CpuMode::NATIVE_M16_X16).is_ok());
    let mut asm = Assembler::new();
    asm.emit(nop())
        .assume_mode(CpuMode::NATIVE_M8_X8)
        .emit(nop());
    // This check does not prove fallthrough assumptions or eventual call returns.
    assert!(asm.assemble(ORIGIN, CpuMode::NATIVE_M16_X16).is_ok());
}

#[test]
fn a_mode_normalizing_prologue_does_not_implicitly_accept_other_entry_modes() {
    let mut asm = Assembler::new();
    asm.emit_label_ref(M::Jsr, A::Absolute, "helper")
        .assume_mode(CpuMode::NATIVE_M8_X8)
        .label("helper")
        .emit(Instruction::new(M::Rep, A::ImmediateByte, O::Byte(0x30)))
        .emit(nop());
    assert!(matches!(
        asm.assemble(ORIGIN, CpuMode::NATIVE_M16_X16),
        Err(AssemblerError::LocalControl(_))
    ));
}

#[test]
fn final_bank_byte_needs_no_fabricated_sequential_instruction() {
    let mut asm = Assembler::new();
    asm.emit(nop());
    assert_eq!(
        asm.assemble(CodeLocation::new(0x80, 0xffff), CpuMode::NATIVE_M8_X8)
            .unwrap()
            .bytes(),
        [0xea]
    );
    let mut branch = Assembler::new();
    branch.emit(Instruction::new(M::Bra, A::Relative8, O::Relative8(-2)));
    assert_eq!(
        branch
            .assemble(CodeLocation::new(0x80, 0xfffe), CpuMode::NATIVE_M8_X8)
            .unwrap()
            .bytes(),
        [0x80, 0xfe]
    );
}

#[test]
fn bank_relative_labels_match_numeric_displacements_across_pc_zero() {
    let origin = CodeLocation::new(0x80, 0);
    for (mnemonic, mode, operand, gap, expected) in [
        (
            M::Brl,
            A::Relative16,
            O::Relative16(i16::MIN),
            0x8000,
            &[0x82, 0, 0x80][..],
        ),
        (
            M::Bra,
            A::Relative8,
            O::Relative8(-4),
            0xfffc,
            &[0x80, 0xfc],
        ),
    ] {
        let assemble = |symbolic| {
            let mut asm = Assembler::new();
            if symbolic {
                asm.emit_label_ref(mnemonic, mode, "target");
            } else {
                asm.emit(Instruction::new(mnemonic, mode, operand.clone()));
            }
            asm.data(vec![0; gap]).label("target").emit(nop());
            asm.assemble(origin, CpuMode::NATIVE_M8_X8).unwrap()
        };
        let symbolic = assemble(true);
        assert_eq!(symbolic, assemble(false));
        assert_eq!(&symbolic.bytes()[..expected.len()], expected);
    }

    // $FF81 - $0002 = -129 modulo 65536, beyond BRA's signed byte.
    let mut too_far = Assembler::new();
    too_far
        .emit_label_ref(M::Bra, A::Relative8, "target")
        .data(vec![0; 0xff7f])
        .label("target")
        .emit(nop());
    assert!(matches!(
        too_far.assemble(origin, CpuMode::Emulation),
        Err(AssemblerError::RelativeOutOfRange { bits: 8, .. })
    ));
}

#[test]
fn a_wrapped_address_may_reference_data_but_a_branch_cannot_enter_it() {
    let origin = CodeLocation::new(0xff, 0);
    let assemble = |mnemonic| {
        let mut asm = Assembler::new();
        asm.emit_label_ref(mnemonic, A::Relative16, "data")
            .data(vec![0; 0xfffc])
            .label("data")
            .data([0xea]);
        asm.assemble(origin, CpuMode::Emulation)
    };
    assert_eq!(&assemble(M::Per).unwrap().bytes()[..3], &[0x62, 0xfc, 0xff]);
    assert!(matches!(
        assemble(M::Brl),
        Err(AssemblerError::LocalControl(error))
            if error.failure == LocalControlFailure::NotInstruction
                && error.site.target == CodeLocation::new(0xff, 0xffff)
    ));
}
