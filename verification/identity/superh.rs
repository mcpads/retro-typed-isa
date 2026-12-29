//! The integer encodings shared by SH-2 and SH-4. See the Renesas SH-1/
//! SH-2/SH-DSP Software Manual, Appendix A, and SH-4 Software Manual §7.3.
//! Instantiate the operand records separately for each public instruction type.
use super::check;
use sh2::Sh2;
use typed_isa_core::TypedIsa;

macro_rules! forms {
    ($emit:ident, $bits:expr, $fields:tt, $($base:literal => $name:ident),+ $(,)?) => {
        $($emit($base | ($bits), $name $fields);)+
    };
}

macro_rules! common_words {
    ($cpu:ident, $emit:ident) => {{
        use $cpu::{Instruction::*, Register};
        for n in 0u16..16 {
            let rn = Register::new(n as u8).unwrap();
            let rm = rn;
            forms!($emit, n << 8, {rm},
                0x0003=>Bsrf,0x0023=>Braf,0x400b=>Jsr,0x402b=>Jmp,
                0x400e=>LdcSr,0x401e=>LdcGbr,0x402e=>LdcVbr,
                0x4007=>LdcLSr,0x4017=>LdcLGbr,0x4027=>LdcLVbr,
                0x400a=>LdsMach,0x401a=>LdsMacl,0x402a=>LdsPr,
                0x4006=>LdsLMach,0x4016=>LdsLMacl,0x4026=>LdsLPr);
            forms!($emit, n << 8, {rn},
                0x0002=>StcSr,0x0012=>StcGbr,0x0022=>StcVbr,
                0x4003=>StcLSr,0x4013=>StcLGbr,0x4023=>StcLVbr,
                0x000a=>StsMach,0x001a=>StsMacl,0x002a=>StsPr,
                0x4002=>StsLMach,0x4012=>StsLMacl,0x4022=>StsLPr,
                0x0029=>MovT,0x4010=>Dt,0x4011=>CmpPz,0x4015=>CmpPl,0x401b=>Tas,
                0x4000=>Shll,0x4001=>Shlr,0x4020=>Shal,0x4021=>Shar,
                0x4008=>Shll2,0x4009=>Shlr2,0x4018=>Shll8,0x4019=>Shlr8,
                0x4028=>Shll16,0x4029=>Shlr16,0x4004=>Rotl,0x4005=>Rotr,
                0x4024=>Rotcl,0x4025=>Rotcr);
            for m in 0u16..16 {
                let rm = Register::new(m as u8).unwrap();
                let fields = n << 8 | m << 4;
                forms!($emit, fields, {rm,rn},
                    0x0004=>MovBR0StoreIndexed,0x0005=>MovWR0StoreIndexed,0x0006=>MovLR0StoreIndexed,
                    0x0007=>MulL,0x000c=>MovBR0LoadIndexed,0x000d=>MovWR0LoadIndexed,
                    0x000e=>MovLR0LoadIndexed,0x000f=>MacL,
                    0x2000=>MovBStore,0x2001=>MovWStore,0x2002=>MovLStore,
                    0x2004=>MovBStorePreDec,0x2005=>MovWStorePreDec,0x2006=>MovLStorePreDec,
                    0x2007=>Div0S,0x2008=>Tst,0x2009=>And,0x200a=>Xor,0x200b=>Or,
                    0x200c=>CmpStr,0x200d=>Xtrct,0x200e=>MulU,0x200f=>MulS,
                    0x3000=>CmpEq,0x3002=>CmpHs,0x3003=>CmpGe,0x3004=>Div1,
                    0x3005=>DmulU,0x3006=>CmpHi,0x3007=>CmpGt,0x3008=>Sub,
                    0x300a=>Subc,0x300b=>Subv,0x300c=>Add,0x300d=>DmulS,
                    0x300e=>Addc,0x300f=>Addv,0x400f=>MacW,
                    0x6000=>MovBLoad,0x6001=>MovWLoad,0x6002=>MovLLoad,0x6003=>MovReg,
                    0x6004=>MovBLoadPostInc,0x6005=>MovWLoadPostInc,0x6006=>MovLLoadPostInc,
                    0x6007=>Not,0x6008=>SwapB,0x6009=>SwapW,0x600a=>Negc,0x600b=>Neg,
                    0x600c=>ExtuB,0x600d=>ExtuW,0x600e=>ExtsB,0x600f=>ExtsW);
                for disp in 0..16 {
                    forms!($emit, fields|u16::from(disp),{disp,rm,rn},0x1000=>MovLDispStore,0x5000=>MovLDispLoad);
                }
            }
            for disp in 0..16 {
                forms!($emit, n<<4|u16::from(disp),{disp,rn},0x8000=>MovBDispStore,0x8100=>MovWDispStore);
                forms!($emit, n<<4|u16::from(disp),{disp,rm},0x8400=>MovBDispLoad,0x8500=>MovWDispLoad);
            }
            for disp in 0..=u8::MAX {
                let fields = n << 8 | u16::from(disp);
                let imm = disp as i8;
                forms!($emit, fields,{disp,rn},0x9000=>MovWPcRel,0xd000=>MovLPcRel);
                forms!($emit, fields,{imm,rn},0x7000=>AddImm,0xe000=>MovImm);
            }
        }
        for imm in 0..=u8::MAX {
            let bits = u16::from(imm);
            forms!($emit, bits,{imm},0xc300=>Trapa,0xc800=>TstImm,0xc900=>AndImm,0xca00=>XorImm,
                0xcb00=>OrImm,0xcc00=>TstB,0xcd00=>AndB,0xce00=>XorB,0xcf00=>OrB);
            let disp = imm;
            forms!($emit, bits,{disp},0xc000=>MovBGbrStore,0xc100=>MovWGbrStore,0xc200=>MovLGbrStore,
                0xc400=>MovBGbrLoad,0xc500=>MovWGbrLoad,0xc600=>MovLGbrLoad,0xc700=>Mova);
            let disp = disp as i8;
            forms!($emit, bits,{disp},0x8900=>Bt,0x8b00=>Bf,0x8d00=>Bts,0x8f00=>Bfs);
            $emit(0x8800 | bits, CmpEqImm { imm: imm as i8 });
        }
        for disp in -2048i16..2048 {
            forms!($emit, disp as u16&0xfff,{disp},0xa000=>Bra,0xb000=>Bsr);
        }
        for (word, insn) in [
            (8, ClrT),
            (9, Nop),
            (0xb, Rts),
            (0x18, SetT),
            (0x19, Div0U),
            (0x1b, Sleep),
            (0x28, ClrMac),
            (0x2b, Rte),
        ] {
            $emit(word, insn);
        }
    }};
}

pub(crate) mod sh4_words;

#[test]
pub(crate) fn sh2_word_and_operand_fields() {
    let mut seen = [false; 65536];
    let mut pair = |word: u16, insn| {
        assert!(!std::mem::replace(&mut seen[word as usize], true));
        check::<Sh2>(0x1000, &word.to_be_bytes(), insn);
    };
    common_words!(sh2, pair);
    assert_eq!(seen.iter().filter(|&&v| v).count(), 53752);
    for word in 0..=u16::MAX {
        if !seen[word as usize] {
            assert!(
                Sh2::decode_one(&word.to_be_bytes(), &0x1000).is_err(),
                "{word:04x}"
            );
        }
    }
}
