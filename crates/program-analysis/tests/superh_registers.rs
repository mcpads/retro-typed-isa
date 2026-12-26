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

// SH-1/SH-2/SH-DSP §6 and SH-4 §9, SHAL and SHLL place the old
// most significant bit in T. The shifted word is a separate output.
#[test]
fn one_bit_left_shifts_distinguish_the_old_msb_from_the_result() {
    for (n, word, t) in [(3u32, 6, 0), (0x8000_0002u32, 4, 1)] {
        for bits in [0x4100, 0x4120] {
            use sh2::{Location as L2, Register as R2, Sh2, SrField as F2};
            let r = L2::Register(R2::R1);
            let flag = L2::SrField(F2::T);
            let facts = RegisterAnalysis::<Sh2>::analyze_with_inputs(
                &[(0, sh2::decode_word(bits).unwrap())],
                0,
                &[r, flag],
                &[(r, n)],
            )
            .unwrap();
            assert_eq!(facts.after(0, &flag).unwrap().constant, Some(t));
            assert_eq!(facts.after(0, &r).unwrap().constant, Some(word));
            use sh4::{
                AnalysisPoint as P, FloatBank, GeneralRegisterBank, Location as L4,
                Sh4Pr0Sz0 as Cpu, SrField as F4,
            };
            let at = P::for_profile::<Cpu>(0, GeneralRegisterBank::Primary, FloatBank::Primary);
            let r = L4::General(at.general_register(sh4::Register::R1));
            let flag = L4::SrField(F4::T);
            let facts = RegisterAnalysis::<Cpu>::analyze_with_inputs(
                &[(0, sh4::decode_word(bits, at.fpscr.unwrap()).unwrap())],
                at,
                &[r, flag],
                &[(r, n)],
            )
            .unwrap();
            assert_eq!(facts.after(0, &flag).unwrap().constant, Some(t));
            assert_eq!(facts.after(0, &r).unwrap().constant, Some(word));
        }
    }
}
