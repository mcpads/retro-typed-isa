//! Renesas REJ09B0318-0600 §§9.28–9.29. The top nibble is fixed.
//! The public comparison checks dispatch from the full word separately.
use super::*;
use crate::{Sh4Pr0Sz0, Sh4Pr0Sz1, Sh4Pr1Sz0, Sh4Pr1Sz1, Sh4Profile};

#[kani::proof]
fn conversion_fields() {
    let n = kani::any::<u8>() & 15;
    let from_fpul: bool = kani::any();
    let m = if from_fpul { 10 } else { 11 };
    let word = u16::from_le_bytes([if from_fpul { 0xad } else { 0xbd }, 0xf0 + n]);
    let index = kani::any::<usize>() & 3;
    let fpscr = [
        Sh4Pr0Sz0::FPSCR,
        Sh4Pr0Sz1::FPSCR,
        Sh4Pr1Sz0::FPSCR,
        Sh4Pr1Sz1::FPSCR,
    ][index];
    let decoded = decode_fxxx(word, n, m, 13, fpscr);
    let admitted = n % 2 == 0 && index == 2;
    match decoded {
        DecodedWord::Instruction(Instruction::Fcnvsd { drn }) => {
            assert!(admitted && from_fpul && drn.index() == n);
        }
        DecodedWord::Instruction(Instruction::Fcnvds { drm }) => {
            assert!(admitted && !from_fpul && drm.index() == n);
        }
        DecodedWord::Unknown { word: w } => assert!(!admitted && w == word),
        _ => panic!("unexpected conversion"),
    }
}

#[kani::proof]
fn conversion_encoding() {
    let n = kani::any::<u8>() & 14;
    let r = DoubleRegister::new(n).unwrap();
    let s = crate::encode_word(&Instruction::Fcnvsd { drn: r }).unwrap();
    let d = crate::encode_word(&Instruction::Fcnvds { drm: r }).unwrap();
    assert_eq!(s.to_le_bytes(), [0xad, 0xf0 + n]);
    assert_eq!(d.to_le_bytes(), [0xbd, 0xf0 + n]);
}
