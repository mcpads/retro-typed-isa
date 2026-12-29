//! Motorola M68000PRM Bcc, BRA, BSR and DBcc. Compute the distances from
//! opcode + 2 and the return site from the end of the complete instruction.
use m68000::{
    AddressRegister, AnalysisPoint, Assembler, AssemblerError, BitNumber, BitOperation,
    BranchDisplacement, BranchKind, BranchSize, CodeLocation, Condition, DataRegister,
    EffectiveAddress, IndexRegister, IndexSize, Instruction, Mc68000, PrivilegeMode, Register,
};
use typed_isa_core::{ControlAction, StaticSemantics};

#[test]
fn only_the_opted_in_sites_may_change_size() {
    let program = Assembler::new()
        .label("loop")
        .bra("loop")
        .bsr("loop")
        .bcc(Condition::Equal, "loop")
        .branch(BranchKind::Subroutine, BranchSize::Byte, "loop")
        .branch(BranchKind::Always, BranchSize::Auto, "loop")
        .assemble(CodeLocation::new(0))
        .unwrap();
    assert_eq!(
        program.bytes(),
        [
            0x60, 0, 0xff, 0xfe, // BRA.W -2
            0x61, 0, 0xff, 0xfa, // BSR.W -6
            0x67, 0, 0xff, 0xf6, // BEQ.W -10
            0x61, 0xf2, // BSR.B -14
            0x60, 0xf0, // BRA.B -16
        ]
    );
}

#[test]
fn widening_at_the_target_can_force_a_backward_branch_and_move_dbcc() {
    let origin = CodeLocation::new(0x00ff_fffc);
    let mut asm = Assembler::new();
    // BSR to the next instruction cannot use a zero byte field. Its
    // extension moves the backward BNE from offset 126 to 128, changing
    // that displacement from -128 to -130 and moving DBF two more bytes.
    asm.label("start")
        .branch(BranchKind::Subroutine, BranchSize::Auto, "next")
        .label("next")
        .emit_all(std::iter::repeat_n(Instruction::Nop, 62))
        .branch(
            BranchKind::Conditional(Condition::NotEqual),
            BranchSize::Auto,
            "start",
        )
        .dbcc(Condition::False, DataRegister::D0, "start")
        .dbcc(Condition::True, DataRegister::D1, "end")
        .label("end");
    let program = asm.assemble(origin).unwrap();
    assert_eq!(&program.bytes()[..4], [0x61, 0, 0, 2]);
    assert_eq!(
        &program.bytes()[128..],
        [
            0x66, 0, 0xff, 0x7e, // BNE -130
            0x51, 0xc8, 0xff, 0x7a, // DBF D0,-134
            0x50, 0xc9, 0, 2, // DBT never takes its encoded branch
        ]
    );
    let continuation = CodeLocation::new(0x0100_0000);
    assert_eq!(program.label_location("next"), Some(continuation));
    let pc = AnalysisPoint::new(origin, PrivilegeMode::User);
    let (_, facts) = Mc68000::decode_with_semantics(program.bytes(), &pc).unwrap();
    assert!(matches!(
        facts.control_flow.action,
        ControlAction::LinkedTransfer { return_site, .. } if return_site.location == continuation
    ));
}

#[test]
fn minimal_and_final_extents_are_checked_independently() {
    let near_end = CodeLocation::new(0xffff_fffc);
    let mut short = Assembler::new();
    short
        .label("self")
        .branch(BranchKind::Always, BranchSize::Auto, "self");
    assert_eq!(short.assemble(near_end).unwrap().bytes(), [0x60, 0xfe]);
    let mut grows = Assembler::new();
    grows
        .branch(BranchKind::Always, BranchSize::Auto, "next")
        .label("next")
        .emit(Instruction::Nop);
    assert!(matches!(
        grows.assemble(CodeLocation::new(0xffff_fffa)),
        Err(AssemblerError::AddressOverflow { node_index: 2, .. })
    ));

    // In the minimal layout the displacement is +32766. Adding the
    // extension moves the destination by another two bytes.
    let mut far = Assembler::new();
    far.branch(BranchKind::Always, BranchSize::Auto, "far")
        .emit_all(std::iter::repeat_n(Instruction::Nop, 16_383))
        .label("far")
        .emit(Instruction::Nop);
    assert_eq!(
        far.assemble(CodeLocation::new(0)),
        Err(AssemblerError::BranchOutOfRange {
            address: 0,
            target: 0x8002
        })
    );
}

#[test]
fn automatic_units_reject_unlabelled_pc_relative_operands() {
    let origin = CodeLocation::new(0x2000);
    for instruction in [
        Instruction::Branch {
            kind: BranchKind::Always,
            displacement: BranchDisplacement::Byte(-2),
        },
        Instruction::DecrementBranch {
            condition: Condition::False,
            register: DataRegister::D0,
            displacement: -2,
        },
        Instruction::LoadEffectiveAddress {
            source: EffectiveAddress::ProgramCounterDisplacement(2),
            destination: AddressRegister::A0,
        },
        Instruction::JumpSubroutine {
            target: EffectiveAddress::ProgramCounterIndex {
                index: IndexRegister {
                    register: Register::Data(DataRegister::D0),
                    size: IndexSize::Word,
                },
                displacement: 0,
            },
        },
        Instruction::Bit {
            operation: BitOperation::Test,
            bit_number: BitNumber::DataRegister(DataRegister::D1),
            destination: EffectiveAddress::ProgramCounterDisplacement(4),
        },
    ] {
        let mut asm = Assembler::new();
        asm.label("start").emit(instruction);
        asm.clone()
            .branch(BranchKind::Always, BranchSize::Byte, "start")
            .assemble(origin)
            .unwrap();
        asm.branch(BranchKind::Always, BranchSize::Auto, "start");
        assert_eq!(
            asm.assemble(origin),
            Err(AssemblerError::UntrackedPcRelative { node_index: 1 })
        );
    }
}

#[test]
fn final_local_checks_use_the_same_bus_mirrors_for_absolute_operands() {
    let origin = CodeLocation::new(0x1000);
    let assemble = |target| {
        Assembler::new()
            .branch(BranchKind::Always, BranchSize::Auto, "after")
            .emit(Instruction::JumpSubroutine {
                target: EffectiveAddress::AbsoluteLong(target),
            })
            .label("after")
            .emit(Instruction::Nop)
            .assemble(origin)
    };
    // JSR is at $1002, and $1004 is inside its absolute operand.
    assert_eq!(
        &assemble(0x0100_1002).unwrap().bytes()[..8],
        [0x60, 6, 0x4e, 0xb9, 1, 0, 0x10, 2]
    );
    assert!(matches!(
        assemble(0x0100_1004),
        Err(AssemblerError::LocalControl(_))
    ));
}
