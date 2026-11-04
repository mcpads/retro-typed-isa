use arm7tdmi::{Condition, Register};
use arm946e_s::{ArmAssembler, ArmInstruction, ThumbAssembler, ThumbInstruction};

#[test]
fn arm_blx_uses_pc_plus_eight_and_preserves_halfword_target_bit() {
    let mut assembler = ArmAssembler::new();
    assembler
        .label("thumb")
        .emit(ArmInstruction::BranchLinkExchangeRegister {
            condition: Condition::Always,
            target: Register::new(1).unwrap(),
        })
        .call_thumb_label("thumb");
    assert!(matches!(
        assembler.assemble(0x1000),
        Err(arm946e_s::ArmAssemblerError::LocalControl(_))
    ));
    let mut external = ArmAssembler::new();
    external.emit(ArmInstruction::BranchLinkExchangeImmediate { displacement: -12 });
    assert_eq!(
        external.assemble(0x1004).unwrap().bytes(),
        [0xfd, 0xff, 0xff, 0xfa]
    );
    external = ArmAssembler::new();
    external.emit(ArmInstruction::BranchLinkExchangeImmediate { displacement: -10 });
    assert_eq!(
        external.assemble(0x1004).unwrap().bytes(),
        [0xfd, 0xff, 0xff, 0xfb]
    );
}

#[test]
fn thumb_blx_uses_the_word_aligned_pc_plus_four_base() {
    let mut assembler = ThumbAssembler::new();
    assembler
        .label("arm")
        .emit(ThumbInstruction::Breakpoint { comment: 0x12 })
        .call_arm_label("arm");
    assert!(matches!(
        assembler.assemble(0x1000),
        Err(arm946e_s::ThumbAssemblerError::LocalControl(_))
    ));
    let mut external = ThumbAssembler::new();
    external.emit(ThumbInstruction::BranchLinkExchangeImmediate { displacement: -4 });
    assert_eq!(
        external.assemble(0x1002).unwrap().bytes(),
        [0xff, 0xf7, 0xfe, 0xef]
    );
}

#[test]
fn declared_data_cannot_silently_misalign_following_code() {
    let mut arm = ArmAssembler::new();
    arm.data([0xaa])
        .emit(ArmInstruction::Breakpoint { comment: 0 });
    assert!(arm.assemble(0).is_err());

    let mut thumb = ThumbAssembler::new();
    thumb
        .data([0xaa])
        .emit(ThumbInstruction::Breakpoint { comment: 0 });
    assert!(thumb.assemble(0).is_err());
}
