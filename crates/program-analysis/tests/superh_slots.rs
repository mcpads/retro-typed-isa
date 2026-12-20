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
