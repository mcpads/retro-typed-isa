use arm7tdmi::{
    ArmAssembler, ArmInstruction, Condition, DataOperation, LowRegister, Operand2, Register,
    RotatedImmediate, ThumbAssembler, ThumbImmediateOperation, ThumbInstruction,
};

fn register(index: u8) -> Register {
    Register::new(index).unwrap()
}

fn low(index: u8) -> LowRegister {
    LowRegister::new(index).unwrap()
}

fn arm_move_one() -> ArmInstruction {
    ArmInstruction::DataProcessing {
        condition: Condition::Always,
        operation: DataOperation::Move,
        set_flags: false,
        destination: register(0),
        first: register(0),
        second: Operand2::Immediate(RotatedImmediate::new(1, 0).unwrap()),
    }
}

#[test]
fn arm_labels_use_the_architectural_pc_plus_eight_base() {
    let mut assembler = ArmAssembler::new();
    assembler
        .label("loop")
        .emit(arm_move_one())
        .branch_to_label(Condition::Always, "loop");
    let program = assembler.assemble(0x1000).unwrap();
    assert_eq!(program.label_location("loop"), Some(0x1000));
    assert_eq!(
        program.bytes(),
        [0x01, 0x00, 0xa0, 0xe3, 0xfd, 0xff, 0xff, 0xea]
    );
}

#[test]
fn thumb_labels_use_the_architectural_pc_plus_four_base() {
    let mut assembler = ThumbAssembler::new();
    assembler
        .label("loop")
        .emit(ThumbInstruction::Immediate {
            operation: ThumbImmediateOperation::Move,
            register: low(0),
            immediate: 1,
        })
        .branch_to_label(Condition::NotEqual, "loop")
        .call_label("loop");
    let program = assembler.assemble(0x1000).unwrap();
    assert_eq!(program.label_location("loop"), Some(0x1000));
    assert_eq!(
        program.bytes(),
        [0x01, 0x20, 0xfd, 0xd1, 0xff, 0xf7, 0xfc, 0xff]
    );
    let [mov, bne, bl] = program.instruction_spans() else {
        panic!("MOV, BNE and the BL pair each occupy one instruction span");
    };
    assert_eq!([mov.offset, bne.offset, bl.offset], [0, 2, 4]);
    assert_eq!(mov.bytes.as_slice(), [0x01, 0x20]);
    assert_eq!(bne.bytes.as_slice(), [0xfd, 0xd1]);
    assert_eq!(bl.bytes.as_slice(), [0xff, 0xf7, 0xfc, 0xff]);
}

#[test]
fn declared_data_cannot_silently_misalign_following_code() {
    let mut arm = ArmAssembler::new();
    arm.data([0xaa]).emit(arm_move_one());
    assert!(arm.assemble(0).is_err());

    let mut thumb = ThumbAssembler::new();
    thumb.data([0xaa]).emit(ThumbInstruction::BranchExchange {
        source: Register::LINK,
    });
    assert!(thumb.assemble(0).is_err());
}

// ARM DDI 0100I A2.7, A4.1.5 and A7.1.13–14. The displacement
// includes the full pipeline bias even when PC reads back as zero.
#[test]
fn local_branches_can_subtract_the_bias_at_the_top_of_memory() {
    let mut arm = ArmAssembler::new();
    arm.label("start")
        .branch_to_label(Condition::Always, "start")
        .call_label(Condition::Always, "start");
    // B . (-8) followed by BL start (-12).
    assert_eq!(
        arm.assemble(0xffff_fff4).unwrap().bytes(),
        [0xfe, 0xff, 0xff, 0xea, 0xfd, 0xff, 0xff, 0xeb]
    );
    let mut thumb = ThumbAssembler::new();
    thumb
        .label("start")
        .jump_label("start")
        .branch_to_label(Condition::NotEqual, "start");
    // B . (-4) followed by BNE start (-6).
    assert_eq!(
        thumb.assemble(0xffff_fffa).unwrap().bytes(),
        [0xfe, 0xe7, 0xfd, 0xd1]
    );
}
