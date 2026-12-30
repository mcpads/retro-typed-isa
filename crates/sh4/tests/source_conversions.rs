//! Renesas SH-4 Software Manual REJ09B0318-0600, §§9.28–9.29.
//! https://www.renesas.com/en/document/mas/sh-4-software-manual#page=182
//! FCNVSD is 1111nnn0 10101101, FCNVDS is 1111mmm0 10111101.
//! Both halves of a codec can agree while reversing the FPUL direction.
use sh4::{
    AnalysisPoint, DoubleRegister, FloatBank, FloatLaneBank, GeneralRegisterBank, Instruction,
    Location, Sh4Pr0Sz0, Sh4Pr0Sz1, Sh4Pr1Sz0, Sh4Pr1Sz1, Sh4Profile,
};
use typed_isa_core::{
    AccessKind, AccessOccurrence, InlineEncode, LocationAccess, StaticSemantics, TypedIsa,
    UnplacedEncode,
};

#[test]
fn decode_the_two_conversion_fields() {
    for n in 0..16_u8 {
        for low in [0xad, 0xbd] {
            let bytes = [low, 0xf0 + n];
            for fpscr in [Sh4Pr0Sz0::FPSCR, Sh4Pr0Sz1::FPSCR, Sh4Pr1Sz1::FPSCR] {
                assert!(sh4::decode_bytes(&bytes, fpscr).is_err());
            }
            let decoded = sh4::decode_bytes(&bytes, Sh4Pr1Sz0::FPSCR);
            if n % 2 != 0 {
                assert!(decoded.is_err());
                continue;
            }
            let reg = DoubleRegister::new(n).unwrap();
            let expected = if low == 0xad {
                Instruction::Fcnvsd { drn: reg }
            } else {
                Instruction::Fcnvds { drm: reg }
            };
            assert_eq!(decoded.unwrap(), expected, "{bytes:02x?}");
        }
    }
}

#[test]
fn encode_each_operand_direction_from_the_manual() {
    for n in (0..16).step_by(2) {
        let reg = DoubleRegister::new(n).unwrap();
        for (op, low) in [
            (Instruction::Fcnvsd { drn: reg }, 0xad),
            (Instruction::Fcnvds { drm: reg }, 0xbd),
        ] {
            let bytes = [low, 0xf0 + n];
            assert_eq!(sh4::encode_word(&op).unwrap(), u16::from_le_bytes(bytes));
            assert_eq!(Sh4Pr1Sz0::encode_one(&op, &0).unwrap().as_slice(), bytes);
            Sh4Pr1Sz0::with_unplaced(&op, |b| assert_eq!(b, bytes)).unwrap();
            Sh4Pr1Sz0::with_encoded(&op, &2, |b| assert_eq!(b, bytes)).unwrap();
            assert!(Sh4Pr0Sz0::encode_one(&op, &0).is_err());
            assert!(Sh4Pr0Sz1::encode_one(&op, &0).is_err());
            assert!(Sh4Pr1Sz1::encode_one(&op, &0).is_err());
        }
    }
}

#[test]
fn check_alignment_then_fpscr_before_exposing_conversion_bytes() {
    let op = Instruction::Fcnvsd {
        drn: DoubleRegister::new(0).unwrap(),
    };
    let rejected = |_: &[u8]| panic!("invalid conversion reached the consumer");
    assert_eq!(
        Sh4Pr0Sz0::with_encoded(&op, &1, rejected),
        Err(sh4::EncodeError::UnalignedCodeLocation { location: 1 })
    );
    assert!(matches!(
        Sh4Pr0Sz1::with_encoded(&op, &2, rejected),
        Err(sh4::EncodeError::FpscrStateMismatch { .. })
    ));
    assert!(matches!(
        Sh4Pr1Sz1::with_unplaced(&op, rejected),
        Err(sh4::EncodeError::FpscrStateMismatch { .. })
    ));
}

#[test]
fn fpul_and_both_selected_lanes_have_opposite_directions() {
    use AccessKind::{Read, Write};
    for (bank, lanes) in [
        (FloatBank::Primary, FloatLaneBank::Primary),
        (FloatBank::Alternate, FloatLaneBank::Extended),
        (FloatBank::Unknown, FloatLaneBank::CurrentUnknown),
    ] {
        let at = AnalysisPoint::for_profile::<Sh4Pr1Sz0>(0, GeneralRegisterBank::Unknown, bank);
        for n in (0..16).step_by(2) {
            for (low, fpul, pair) in [(0xad, Read, Write), (0xbd, Write, Read)] {
                let op = sh4::decode_bytes(&[low, 0xf0 + n], Sh4Pr1Sz0::FPSCR).unwrap();
                let sem = Sh4Pr1Sz0::semantics(&op, &at).unwrap();
                let data: Vec<_> = sem
                    .location_accesses
                    .into_iter()
                    .filter(|a| matches!(a.location, Location::Fpul | Location::FloatLane { .. }))
                    .collect();
                assert_eq!(data.len(), 3);
                let access = |location, kind| LocationAccess {
                    location,
                    kind,
                    occurrence: AccessOccurrence::Always,
                };
                assert!(data.contains(&access(Location::Fpul, fpul)));
                for index in [n, n + 1] {
                    assert!(
                        data.contains(&access(Location::FloatLane { bank: lanes, index }, pair))
                    );
                }
            }
        }
    }
}
