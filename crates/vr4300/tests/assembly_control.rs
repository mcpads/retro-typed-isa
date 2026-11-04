use typed_isa_core::LocalControlFailure;
use vr4300::{
    Assembler, AssemblerError, Cp0Register, EqualityCondition, GeneralRegister, Instruction,
    StatusFr, decode_word,
};

#[test]
fn taken_delay_slots_must_preserve_the_declared_fr_profile() {
    for status_fr in [StatusFr::Zero, StatusFr::One] {
        for likely in [false, true] {
            for writes_status in [false, true] {
                let mut asm = Assembler::new();
                asm.equality_branch_to_label(
                    EqualityCondition::Equal,
                    likely,
                    GeneralRegister::T0,
                    GeneralRegister::T1,
                    "target",
                );
                asm.emit(if writes_status {
                    Instruction::MoveToCp0 {
                        doubleword: false,
                        source: GeneralRegister::T0,
                        destination: Cp0Register::Status,
                    }
                } else {
                    decode_word(0, 0x8000_0004, status_fr).unwrap()
                });
                asm.label("target")
                    .emit(decode_word(0, 0x8000_0008, status_fr).unwrap());
                let result = asm.assemble(0x8000_0000, status_fr);
                if writes_status {
                    let AssemblerError::LocalControl(error) = result.unwrap_err() else {
                        panic!()
                    };
                    assert_eq!(error.failure, LocalControlFailure::UnavailableState);
                } else {
                    assert!(result.is_ok());
                }
            }
        }
    }
}

#[test]
fn omitted_or_non_instruction_slots_do_not_prove_local_arrival_state() {
    for data in [false, true] {
        let mut asm = Assembler::new();
        asm.label("target").jump_to_label(false, "target");
        if data {
            asm.data([0, 0, 0, 0]);
        }
        let AssemblerError::LocalControl(error) =
            asm.assemble(0x8000_0000, StatusFr::Zero).unwrap_err()
        else {
            panic!()
        };
        assert_eq!(error.failure, LocalControlFailure::UnavailableState);
    }
}
