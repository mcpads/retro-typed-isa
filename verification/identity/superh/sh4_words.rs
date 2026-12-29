//! Renesas SH-4 Software Manual, REJ09B0318-0600, §§2, 7 and 9.38.
//! https://www.renesas.com/en/document/mas/sh-4-software-manual
//! The DRn label at 1111nnn1mmmm0110 in table 7.12 disagrees with
//! its selector and the indexed XDn load in §9.38. Use the latter.
use crate::check;
use sh4::{
    BankedRegister, DoubleRegister, ExtendedDoubleRegister, FloatRegister, FpuPairRegister,
    Instruction::{self, *},
    Register, Sh4Pr0Sz0, Sh4Pr0Sz1, Sh4Pr1Sz0, Sh4Pr1Sz1, VectorRegister,
};
use typed_isa_core::TypedIsa;

fn controls(mut emit: impl FnMut(u16, Instruction)) {
    for (word, i) in [(0x38, Ldtlb), (0x48, ClrS), (0x58, SetS)] {
        emit(word, i);
    }
    for n in 0u16..16 {
        let rn = Register::new(n as u8).unwrap();
        let rm = rn;
        forms!(emit, n<<8, {rn},
            0x0032=>StcSsr,0x0042=>StcSpc,0x003a=>StcSgr,0x00fa=>StcDbr,
            0x4033=>StcLSsr,0x4043=>StcLSpc,0x4032=>StcLSgr,0x40f2=>StcLDbr,
            0x005a=>StsFpul,0x006a=>StsFpscr,0x4052=>StsLFpul,0x4062=>StsLFpscr,
            0x0083=>Pref,0x0093=>Ocbi,0x00a3=>Ocbp,0x00b3=>Ocbwb,0x00c3=>MovcaL);
        forms!(emit, n<<8, {rm},
            0x403e=>LdcSsr,0x404e=>LdcSpc,0x40fa=>LdcDbr,
            0x4037=>LdcLSsr,0x4047=>LdcLSpc,0x40f6=>LdcLDbr,
            0x405a=>LdsFpul,0x406a=>LdsFpscr,0x4056=>LdsLFpul,0x4066=>LdsLFpscr);
        for b in 0..8 {
            let bank = BankedRegister::new(b as u8).unwrap();
            forms!(emit,n<<8|b<<4,{rm,bank},0x408e=>LdcBank,0x4087=>LdcLBank);
            forms!(emit,n<<8|b<<4,{bank,rn},0x0082=>StcBank,0x4083=>StcLBank);
        }
        for m in 0..16 {
            let rm = Register::new(m as u8).unwrap();
            forms!(emit,n<<8|m<<4,{rm,rn},0x400c=>Shad,0x400d=>Shld);
        }
    }
}

fn transfer(selector: u8) -> FpuPairRegister {
    if selector & 1 == 0 {
        FpuPairRegister::Double(DoubleRegister::new(selector).unwrap())
    } else {
        FpuPairRegister::Extended(ExtendedDoubleRegister::new(selector - 1).unwrap())
    }
}

fn floating(pr: bool, sz: bool, mut emit: impl FnMut(u16, Instruction)) {
    if pr && sz {
        return;
    }
    for n in 0..16u8 {
        let h = 0xf000 | u16::from(n) << 8;
        let rn = Register::new(n).unwrap();
        let frn = FloatRegister::new(n).unwrap();
        emit(h | 0x0d, Fsts { frn });
        emit(h | 0x1d, Flds { frm: frn });
        if !pr {
            forms!(emit,h,{frn},0x2d=>Float,0x4d=>Fneg,0x5d=>Fabs,0x6d=>Fsqrt,
                    0x8d=>Fldi0,0x9d=>Fldi1);
            emit(h | 0x3d, Ftrc { frm: frn });
        } else if n % 2 == 0 {
            let drn = DoubleRegister::new(n).unwrap();
            let drm = drn;
            forms!(emit,h,{drn},0x2d=>FloatDouble,0x4d=>FnegDouble,
                    0x5d=>FabsDouble,0x6d=>FsqrtDouble,0xad=>Fcnvsd);
            forms!(emit,h,{drm},0x3d=>FtrcDouble,0xbd=>Fcnvds);
        }
        for m in 0..16u8 {
            let bits = h | u16::from(m) << 4;
            let rm = Register::new(m).unwrap();
            let frm = FloatRegister::new(m).unwrap();
            if sz {
                let source = transfer(m);
                let destination = transfer(n);
                forms!(emit,bits,{rm,destination},6=>FmovPairLoadIndexed,8=>FmovPairLoad,9=>FmovPairLoadPostInc);
                forms!(emit,bits,{source,rn},7=>FmovPairStoreIndexed,10=>FmovPairStore,11=>FmovPairStorePreDec);
                emit(
                    bits | 12,
                    FmovPair {
                        source,
                        destination,
                    },
                );
            } else {
                forms!(emit,bits,{rm,frn},6=>FmovLoadIndexed,8=>FmovLoad,9=>FmovLoadPostInc);
                forms!(emit,bits,{frm,rn},7=>FmovStoreIndexed,10=>FmovStore,11=>FmovStorePreDec);
                emit(bits | 12, Fmov { frm, frn });
            }
            if !pr {
                forms!(emit,bits,{frm,frn},0=>Fadd,1=>Fsub,2=>Fmul,3=>Fdiv,
                    4=>FcmpEq,5=>FcmpGt,14=>Fmac);
            } else if n % 2 == 0 && m % 2 == 0 {
                let drm = DoubleRegister::new(m).unwrap();
                let drn = DoubleRegister::new(n).unwrap();
                forms!(emit,bits,{drm,drn},0=>FaddDouble,1=>FsubDouble,2=>FmulDouble,
                    3=>FdivDouble,4=>FcmpEqDouble,5=>FcmpGtDouble);
            }
        }
    }
    if !pr {
        emit(0xfbfd, Frchg);
        emit(0xf3fd, Fschg);
        for n in 0..4 {
            let fvn = VectorRegister::new(4 * n).unwrap();
            emit(0xf1fd | u16::from(n) << 10, Ftrv { fvn });
            for m in 0..4 {
                let fvm = VectorRegister::new(4 * m).unwrap();
                emit(
                    0xf0ed | u16::from(n) << 10 | u16::from(m) << 8,
                    Fipr { fvm, fvn },
                );
            }
        }
    }
}

fn verify<P: TypedIsa<Instruction = Instruction, CodeLocation = u32>>(
    pr: bool,
    sz: bool,
    assigned: usize,
) {
    let mut table = vec![None; 65536];
    let mut emit = |word: u16, i| {
        assert!(table[word as usize].replace(i).is_none(), "{word:04x}");
    };
    common_words!(sh4, emit);
    controls(&mut emit);
    floating(pr, sz, emit);
    assert_eq!(table.iter().flatten().count(), assigned);
    for word in 0..=u16::MAX {
        let bytes = word.to_le_bytes();
        match &table[word as usize] {
            Some(i) => check::<P>(0x1000, &bytes, *i),
            None => assert!(
                P::decode_one(&bytes, &0x1000).is_err(),
                "{} {word:04x}",
                P::PROFILE_ID
            ),
        }
    }
    // An identical raw field may denote a different instruction in this
    // profile. The foreign typed value must still be rejected.
    for (precision, size) in [(false, false), (false, true), (true, false)] {
        floating(precision, size, |word, i| {
            if table[word as usize].as_ref() != Some(&i) {
                assert!(P::form(&i).is_err(), "{} {i:?}", P::PROFILE_ID);
                assert!(
                    P::encode_one(&i, &0x1000).is_err(),
                    "{} {i:?}",
                    P::PROFILE_ID
                );
            }
        });
    }
}

#[test]
pub(crate) fn every_word_in_every_precision_and_transfer_mode() {
    verify::<Sh4Pr0Sz0>(false, false, 58961);
    verify::<Sh4Pr0Sz1>(false, true, 58961);
    verify::<Sh4Pr1Sz0>(true, false, 57475);
    verify::<Sh4Pr1Sz1>(true, true, 55211);
}
