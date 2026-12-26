//! SH-1/SH-2/SH-DSP Software Manual §6 and SH-4 Software Manual §9.
//! EXTS uses the low byte or word, independent of the discarded upper bits.
use program_analysis::RegisterAnalysis;
use sh4::{
    AnalysisPoint, FloatBank, GeneralRegisterBank, Sh4Pr0Sz0, Sh4Pr0Sz1, Sh4Pr1Sz0, Sh4Pr1Sz1,
};

#[test]
fn sign_and_zero_extension_use_the_input_before_overwriting_the_same_register() {
    for (low, byte, word) in [
        (0x007f, 0x7f, 0x7f),
        (0x0080, 0xffff_ff80, 0x80),
        (0x7fff, 0xffff_ffff, 0x7fff),
        (0x8000, 0, 0xffff_8000),
        (0xff01, 1, 0xffff_ff01),
    ] {
        for (op, want) in [
            (0x622c, low & 255),
            (0x622d, low),
            (0x622e, byte),
            (0x622f, word),
        ] {
            let old = 0xa537_0000 | low;
            let r = sh2::Location::Register(sh2::Register::R2);
            let ins = sh2::decode_word(op).unwrap();
            let f = RegisterAnalysis::<sh2::Sh2>::analyze_with_inputs(
                &[(0, ins)],
                0,
                std::slice::from_ref(&r),
                &[(r, old)],
            )
            .unwrap();
            assert_eq!(f.after(0, &r).unwrap().constant, Some(want));
            macro_rules! banked {
                ($cpu:ty) => {{
                    use sh4::{
                        BankedRegister, GeneralRegisterLocation::*, Location::General, Register,
                    };
                    let at = AnalysisPoint::for_profile::<$cpu>(
                        0,
                        GeneralRegisterBank::Banked,
                        FloatBank::Primary,
                    );
                    let r = General(Banked(BankedRegister::new(2).unwrap()));
                    let other = General(Primary(Register::R2));
                    let ins = sh4::decode_word(op, at.fpscr.unwrap()).unwrap();
                    let f = RegisterAnalysis::<$cpu>::analyze_with_inputs(
                        &[(0, ins)],
                        at,
                        &[r, other],
                        &[(r, old), (other, 77)],
                    )
                    .unwrap();
                    assert_eq!(f.after(0, &r).unwrap().constant, Some(want));
                    assert_eq!(f.after(0, &other).unwrap().constant, Some(77));
                }};
            }
            banked!(Sh4Pr0Sz0);
            banked!(Sh4Pr0Sz1);
            banked!(Sh4Pr1Sz0);
            banked!(Sh4Pr1Sz1);
        }
    }
}
