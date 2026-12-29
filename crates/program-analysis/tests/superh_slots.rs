//! SH-1/SH-2/SH-DSP Software Manual §6, Delay_Slot, and SH-4 Software
//! Manual §5, Slot Illegal Instruction Exception. Only unconditional
//! exclusions are tested here. Privilege is not an input to this policy.
use program_analysis::RegisterProfile;
use sh4::{AnalysisPoint, FloatBank, GeneralRegisterBank, Sh4Pr0Sz0, Sh4Profile};

#[test]
fn slot_rules_follow_the_two_manuals_for_every_decoded_word() {
    let at = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(
        0x1002,
        GeneralRegisterBank::Primary,
        FloatBank::Primary,
    );
    for word in 0..=u16::MAX {
        let delayed = matches!(word >> 12, 0xa | 0xb)
            || matches!(word >> 8, 0x8d | 0x8f)
            || matches!(word & 0xf0ff, 0x0003 | 0x0023 | 0x400b | 0x402b)
            || matches!(word, 0x000b | 0x002b);
        let transfer = delayed || matches!(word >> 8, 0x89 | 0x8b | 0xc3);
        let pc_relative = matches!(word >> 12, 0x9 | 0xd) || word >> 8 == 0xc7;
        if let Ok(op) = sh2::decode_word(word) {
            assert_eq!(op.has_delay_slot(), delayed, "SH-2 {word:04x}");
            assert_eq!(op.is_illegal_delay_slot(), transfer, "SH-2 {word:04x}");
            // SH-2 permits these PC-relative operations but resolving them
            // in a slot needs the branch destination.
            assert_eq!(
                sh2::Sh2::slot(&op, &0x1002),
                !transfer && !pc_relative,
                "SH-2 {word:04x}"
            );
        }
        if let Ok(op) = sh4::decode_word(word, Sh4Pr0Sz0::FPSCR) {
            let load_sr = matches!(word & 0xf0ff, 0x4007 | 0x400e);
            let forbidden = transfer || pc_relative || load_sr || word == 0xfffd;
            assert_eq!(op.has_delay_slot(), delayed, "SH-4 {word:04x}");
            assert_eq!(op.is_illegal_delay_slot(), forbidden, "SH-4 {word:04x}");
            assert_eq!(Sh4Pr0Sz0::slot(&op, &at), !forbidden, "SH-4 {word:04x}");
        }
    }
}

#[test]
fn a_scratch_sequence_cannot_separate_a_branch_from_its_slot() {
    use program_analysis::{RegisterAnalysis, guarded::ScratchError};
    use sh2::{Instruction, Sh2};
    let branch = sh2::decode_word(0xa000).unwrap();
    let old =
        RegisterAnalysis::<Sh2>::analyze(&[(0, branch), (2, Instruction::Nop)], 0, &[]).unwrap();
    assert_eq!(
        old.verify_scratch_before(1, &[Instruction::Nop], &[], |_, _| false),
        Err(ScratchError::DelaySlot(1))
    );
}

#[test]
fn scratch_code_must_leave_the_sh4_register_bank_context_intact() {
    use program_analysis::{RegisterAnalysis, guarded::ScratchError};
    let at = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(
        0x1000,
        GeneralRegisterBank::Primary,
        FloatBank::Primary,
    );
    let old = RegisterAnalysis::<Sh4Pr0Sz0>::analyze(&[(0x1000, sh4::Instruction::Nop)], at, &[])
        .unwrap();
    let mov = sh4::decode_word(0xe001, Sh4Pr0Sz0::FPSCR).unwrap();
    old.verify_scratch_before(0, &[mov], &[], |_, _| false)
        .unwrap();
    assert!(matches!(
        old.verify_scratch_before(0, &[sh4::Instruction::Frchg], &[], |_, _| false),
        Err(ScratchError::Unsupported(0, _))
    ));
}
