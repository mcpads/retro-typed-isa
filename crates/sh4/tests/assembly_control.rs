use sh4::{
    Assembler, AssemblerError, FpscrState, FpuPrecision, FpuTransferSize, Instruction, Register,
};
use typed_isa_core::LocalControlFailure;

fn state(pair: bool) -> FpscrState {
    FpscrState::new(
        FpuPrecision::Single,
        if pair {
            FpuTransferSize::Pair
        } else {
            FpuTransferSize::Single
        },
    )
}

#[test]
fn local_delayed_transfers_use_the_actual_slots_fpscr_successor() {
    for form in ["bra", "bsr", "bts", "bfs"] {
        for changed_target in [false, true] {
            let mut asm = Assembler::new();
            match form {
                "bra" => asm.bra("target"),
                "bsr" => asm.bsr("target"),
                "bts" => asm.bts("target"),
                _ => asm.bfs("target"),
            };
            asm.emit(Instruction::Fschg)
                .label("target")
                .assume_fpscr(state(changed_target))
                .emit(Instruction::Nop);
            let result = asm.assemble(0x1000, state(false));
            if changed_target {
                assert!(result.is_ok(), "{result:?}");
            } else {
                let AssemblerError::LocalControl(error) = result.unwrap_err() else {
                    panic!()
                };
                assert_eq!(
                    error.failure,
                    LocalControlFailure::StateMismatch {
                        arrival: state(true),
                        required: state(false)
                    }
                );
            }
        }
    }
}

#[test]
fn non_delayed_transfers_and_slot_entry_assumptions_cannot_change_fpscr() {
    let mut asm = Assembler::new();
    asm.bt("target")
        .assume_fpscr(state(true))
        .label("target")
        .emit(Instruction::Nop);
    assert!(matches!(
        asm.assemble(0x1000, state(false)),
        Err(AssemblerError::LocalControl(_))
    ));
    let mut asm = Assembler::new();
    asm.bra("target")
        .assume_fpscr(state(true))
        .label("slot")
        .emit(Instruction::Nop)
        .label("target")
        .emit(Instruction::Nop);
    let AssemblerError::LocalControl(error) = asm.assemble(0x1000, state(false)).unwrap_err()
    else {
        panic!()
    };
    assert_eq!(error.labels, ["slot"]);
    assert_eq!(error.site.target, 0x1002);
}

#[test]
fn runtime_fpscr_slot_write_cannot_prove_a_local_entry_state() {
    let mut asm = Assembler::new();
    asm.bra("target")
        .emit(Instruction::LdsFpscr { rm: Register::R0 })
        .label("target")
        .emit(Instruction::Nop);
    let AssemblerError::LocalControl(error) = asm.assemble(0x1000, state(false)).unwrap_err()
    else {
        panic!()
    };
    assert_eq!(error.failure, LocalControlFailure::UnavailableState);
}

#[test]
fn pool_padding_counts_in_label_offsets_and_pool_data_is_not_a_control_entry() {
    let mut asm = Assembler::new();
    asm.mov_l_literal(0x12345678, Register::R1)
        .emit_literal_pool()
        .label("after_pool")
        .emit(Instruction::Nop)
        .label("end");
    let program = asm.assemble(0x1000, state(false)).unwrap();
    assert_eq!(
        program
            .resolved_labels()
            .iter()
            .map(|label| (label.name.as_str(), label.offset, label.location))
            .collect::<Vec<_>>(),
        [("after_pool", 8, 0x1008), ("end", 10, 0x100a)]
    );
    let mut bad = Assembler::new();
    bad.mov_l_literal(0x12345678, Register::R1)
        .bt("pool")
        .label("pool")
        .emit_literal_pool();
    let AssemblerError::LocalControl(error) = bad.assemble(0x1000, state(false)).unwrap_err()
    else {
        panic!()
    };
    assert_eq!(error.failure, LocalControlFailure::NotInstruction);
}
