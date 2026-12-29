//! IBM Gekko User's Manual, Appendix A and 750CL Tables A-1, B-1, B-4.
//! https://doc.kodewerx.org/documents/gekko_user_manual.pdf
//! https://fail0verflow.com/media/files/ppc_750cl.pdf
//! We use D/S=9, A=3, B=5, C=7 to distinguish field order. Table B-1
//! misprints ps_merge10. Its individual diagram and Table B-4 agree on
//! XO 592. For sc, XO arithmetic and fctiw use the 32-bit instruction
//! diagrams where the printed column widths in Appendix A do not add up.
use super::check;
use powerpc_gekko_750cl::{
    self as p, Instruction, InstructionForm as I, Operand as O, PowerPc750Cl, PowerPcGekko,
};

fn forms<const N: usize>(operands: [O; N], rows: &[(I, u32)]) {
    for &(form, word) in rows {
        let expected = Instruction::new(form, operands).unwrap();
        check::<PowerPcGekko>(0, &word.to_be_bytes(), expected.clone());
        check::<PowerPc750Cl>(0, &word.to_be_bytes(), expected);
    }
}

fn g(n: u8) -> O {
    O::GeneralRegister(p::GeneralRegister::new(n).unwrap())
}
fn f(n: u8) -> O {
    O::FloatingRegister(p::FloatingRegister::new(n).unwrap())
}
fn bit(n: u8) -> O {
    O::ConditionRegisterBit(p::ConditionRegisterBit::new(n).unwrap())
}
fn field(n: u8) -> O {
    O::ConditionRegisterField(p::ConditionRegisterField::new(n).unwrap())
}
fn index(n: u8) -> O {
    O::ShiftOrMaskBit(p::BitIndex::new(n).unwrap())
}

#[test]
pub(crate) fn floating_and_paired_arithmetic() {
    forms(
        [field(6), f(3), f(5)],
        &[
            (I::PsCmpu0, 0x1303_2800),
            (I::PsCmpo0, 0x1303_2840),
            (I::PsCmpu1, 0x1303_2880),
            (I::PsCmpo1, 0x1303_28c0),
            (I::Fcmpu, 0xff03_2800),
            (I::Fcmpo, 0xff03_2840),
        ],
    );
    forms(
        [f(9), f(3), f(5)],
        &[
            (I::PsDiv, 0x1123_2824),
            (I::PsSub, 0x1123_2828),
            (I::PsAdd, 0x1123_282a),
            (I::PsMerge00, 0x1123_2c20),
            (I::PsMerge01, 0x1123_2c60),
            (I::PsMerge10, 0x1123_2ca0),
            (I::PsMerge11, 0x1123_2ce0),
            (I::Fdivs, 0xed23_2824),
            (I::Fsubs, 0xed23_2828),
            (I::Fadds, 0xed23_282a),
            (I::Fdiv, 0xfd23_2824),
            (I::Fsub, 0xfd23_2828),
            (I::Fadd, 0xfd23_282a),
        ],
    );
    forms(
        [f(9), f(3), f(7)],
        &[
            (I::PsMuls0, 0x1123_01d8),
            (I::PsMuls1, 0x1123_01da),
            (I::PsMul, 0x1123_01f2),
            (I::Fmuls, 0xed23_01f2),
            (I::Fmul, 0xfd23_01f2),
        ],
    );
    // Fused and select syntax uses D,A,C,B although B precedes C in the word.
    forms(
        [f(9), f(3), f(7), f(5)],
        &[
            (I::PsSum0, 0x1123_29d4),
            (I::PsSum1, 0x1123_29d6),
            (I::PsMadds0, 0x1123_29dc),
            (I::PsMadds1, 0x1123_29de),
            (I::PsSel, 0x1123_29ee),
            (I::PsMsub, 0x1123_29f8),
            (I::PsMadd, 0x1123_29fa),
            (I::PsNmsub, 0x1123_29fc),
            (I::PsNmadd, 0x1123_29fe),
            (I::Fmsubs, 0xed23_29f8),
            (I::Fmadds, 0xed23_29fa),
            (I::Fnmsubs, 0xed23_29fc),
            (I::Fnmadds, 0xed23_29fe),
            (I::Fsel, 0xfd23_29ee),
            (I::Fmsub, 0xfd23_29f8),
            (I::Fmadd, 0xfd23_29fa),
            (I::Fnmsub, 0xfd23_29fc),
            (I::Fnmadd, 0xfd23_29fe),
        ],
    );
    forms(
        [f(9), f(5)],
        &[
            (I::PsRes, 0x1120_2830),
            (I::PsRsqrte, 0x1120_2834),
            (I::PsNeg, 0x1120_2850),
            (I::PsMr, 0x1120_2890),
            (I::PsNabs, 0x1120_2910),
            (I::PsAbs, 0x1120_2a10),
            (I::Fres, 0xed20_2830),
            (I::Frsp, 0xfd20_2818),
            (I::Fctiw, 0xfd20_281c),
            (I::Fctiwz, 0xfd20_281e),
            (I::Frsqrte, 0xfd20_2834),
            (I::Fneg, 0xfd20_2850),
            (I::Fmr, 0xfd20_2890),
            (I::Fnabs, 0xfd20_2910),
            (I::Fabs, 0xfd20_2a10),
        ],
    );
}

#[test]
fn storage() {
    let width = O::PairedSingleWidth(p::PairedSingleWidth::Single);
    let quant = O::QuantizationRegister(p::QuantizationRegister::new(3).unwrap());
    forms(
        [f(9), g(3), g(5), width, quant],
        &[
            (I::PsqLx, 0x1123_2d8c),
            (I::PsqStx, 0x1123_2d8e),
            (I::PsqLux, 0x1123_2dcc),
            (I::PsqStux, 0x1123_2dce),
        ],
    );
    forms(
        [f(9), O::SignedImmediate(-1193), g(3), width, quant],
        &[
            (I::PsqL, 0xe123_bb57),
            (I::PsqLu, 0xe523_bb57),
            (I::PsqSt, 0xf123_bb57),
            (I::PsqStu, 0xf523_bb57),
        ],
    );
    forms(
        [g(9), O::MemoryOffset(0xb57), g(3)],
        &[
            (I::Lwz, 0x8123_0b57),
            (I::Lwzu, 0x8523_0b57),
            (I::Lbz, 0x8923_0b57),
            (I::Lbzu, 0x8d23_0b57),
            (I::Stw, 0x9123_0b57),
            (I::Stwu, 0x9523_0b57),
            (I::Stb, 0x9923_0b57),
            (I::Stbu, 0x9d23_0b57),
            (I::Lhz, 0xa123_0b57),
            (I::Lhzu, 0xa523_0b57),
            (I::Lha, 0xa923_0b57),
            (I::Lhau, 0xad23_0b57),
            (I::Sth, 0xb123_0b57),
            (I::Sthu, 0xb523_0b57),
            (I::Lmw, 0xb923_0b57),
            (I::Stmw, 0xbd23_0b57),
        ],
    );
    forms(
        [f(9), O::MemoryOffset(0xb57), g(3)],
        &[
            (I::Lfs, 0xc123_0b57),
            (I::Lfsu, 0xc523_0b57),
            (I::Lfd, 0xc923_0b57),
            (I::Lfdu, 0xcd23_0b57),
            (I::Stfs, 0xd123_0b57),
            (I::Stfsu, 0xd523_0b57),
            (I::Stfd, 0xd923_0b57),
            (I::Stfdu, 0xdd23_0b57),
        ],
    );
    forms(
        [g(9), g(3), g(5)],
        &[
            (I::Lwarx, 0x7d23_2828),
            (I::Lwzx, 0x7d23_282e),
            (I::Lwzux, 0x7d23_286e),
            (I::Lbzx, 0x7d23_28ae),
            (I::Lbzux, 0x7d23_28ee),
            (I::Stwcx_, 0x7d23_292d),
            (I::Stwx, 0x7d23_292e),
            (I::Stwux, 0x7d23_296e),
            (I::Stbx, 0x7d23_29ae),
            (I::Stbux, 0x7d23_29ee),
            (I::Lhzx, 0x7d23_2a2e),
            (I::Eciwx, 0x7d23_2a6c),
            (I::Lhzux, 0x7d23_2a6e),
            (I::Lhax, 0x7d23_2aae),
            (I::Lhaux, 0x7d23_2aee),
            (I::Sthx, 0x7d23_2b2e),
            (I::Ecowx, 0x7d23_2b6c),
            (I::Sthux, 0x7d23_2b6e),
            (I::Lswx, 0x7d23_2c2a),
            (I::Lwbrx, 0x7d23_2c2c),
            (I::Stswx, 0x7d23_2d2a),
            (I::Stwbrx, 0x7d23_2d2c),
            (I::Lhbrx, 0x7d23_2e2c),
            (I::Sthbrx, 0x7d23_2f2c),
        ],
    );
    forms(
        [f(9), g(3), g(5)],
        &[
            (I::Lfsx, 0x7d23_2c2e),
            (I::Lfsux, 0x7d23_2c6e),
            (I::Lfdx, 0x7d23_2cae),
            (I::Lfdux, 0x7d23_2cee),
            (I::Stfsx, 0x7d23_2d2e),
            (I::Stfsux, 0x7d23_2d6e),
            (I::Stfdx, 0x7d23_2dae),
            (I::Stfdux, 0x7d23_2dee),
            (I::Stfiwx, 0x7d23_2fae),
        ],
    );
    forms(
        [
            g(9),
            g(3),
            O::StringByteCount(p::StringByteCount::new(4).unwrap()),
        ],
        &[(I::Lswi, 0x7d23_24aa), (I::Stswi, 0x7d23_25aa)],
    );
    forms(
        [g(3), g(5)],
        &[
            (I::DcbzL, 0x1003_2fec),
            (I::Dcbst, 0x7c03_286c),
            (I::Dcbf, 0x7c03_28ac),
            (I::Dcbtst, 0x7c03_29ec),
            (I::Dcbt, 0x7c03_2a2c),
            (I::Dcbi, 0x7c03_2bac),
            (I::Icbi, 0x7c03_2fac),
            (I::Dcbz, 0x7c03_2fec),
        ],
    );
}

#[test]
fn integer_and_bits() {
    let signed = O::SignedImmediate(-28108);
    let unsigned = O::UnsignedImmediate(0x9234);
    let trap = O::TrapCondition(p::TrapCondition::new(25).unwrap());
    forms([trap, g(3), signed], &[(I::Twi, 0x0f23_9234)]);
    forms([trap, g(3), g(5)], &[(I::Tw, 0x7f23_2808)]);
    forms(
        [g(9), g(3), signed],
        &[
            (I::Mulli, 0x1d23_9234),
            (I::Subfic, 0x2123_9234),
            (I::Addic, 0x3123_9234),
            (I::Addic_, 0x3523_9234),
            (I::Addi, 0x3923_9234),
            (I::Addis, 0x3d23_9234),
        ],
    );
    forms([field(6), g(3), unsigned], &[(I::Cmpli, 0x2b03_9234)]);
    forms([field(6), g(3), signed], &[(I::Cmpi, 0x2f03_9234)]);
    forms(
        [field(6), g(3), g(5)],
        &[(I::Cmp, 0x7f03_2800), (I::Cmpl, 0x7f03_2840)],
    );
    forms(
        [g(3), g(9), index(5), index(13), index(17)],
        &[(I::Rlwimi, 0x5123_2b62), (I::Rlwinm, 0x5523_2b62)],
    );
    forms(
        [g(3), g(9), g(5), index(13), index(17)],
        &[(I::Rlwnm, 0x5d23_2b62)],
    );
    forms(
        [g(3), g(9), unsigned],
        &[
            (I::Ori, 0x6123_9234),
            (I::Oris, 0x6523_9234),
            (I::Xori, 0x6923_9234),
            (I::Xoris, 0x6d23_9234),
            (I::Andi_, 0x7123_9234),
            (I::Andis_, 0x7523_9234),
        ],
    );
    forms(
        [g(9), g(3), g(5)],
        &[
            (I::Subfc, 0x7d23_2810),
            (I::Addc, 0x7d23_2814),
            (I::Mulhwu, 0x7d23_2816),
            (I::Subf, 0x7d23_2850),
            (I::Mulhw, 0x7d23_2896),
            (I::Subfe, 0x7d23_2910),
            (I::Adde, 0x7d23_2914),
            (I::Mullw, 0x7d23_29d6),
            (I::Add, 0x7d23_2a14),
            (I::Divwu, 0x7d23_2b96),
            (I::Divw, 0x7d23_2bd6),
        ],
    );
    forms(
        [g(3), g(9), g(5)],
        &[
            (I::Slw, 0x7d23_2830),
            (I::And, 0x7d23_2838),
            (I::Andc, 0x7d23_2878),
            (I::Nor, 0x7d23_28f8),
            (I::Eqv, 0x7d23_2a38),
            (I::Xor, 0x7d23_2a78),
            (I::Orc, 0x7d23_2b38),
            (I::Or, 0x7d23_2b78),
            (I::Nand, 0x7d23_2bb8),
            (I::Srw, 0x7d23_2c30),
            (I::Sraw, 0x7d23_2e30),
        ],
    );
    forms(
        [g(3), g(9)],
        &[
            (I::Cntlzw, 0x7d23_0034),
            (I::Extsh, 0x7d23_0734),
            (I::Extsb, 0x7d23_0774),
        ],
    );
    forms(
        [g(9), g(3)],
        &[
            (I::Neg, 0x7d23_00d0),
            (I::Subfze, 0x7d23_0190),
            (I::Addze, 0x7d23_0194),
            (I::Subfme, 0x7d23_01d0),
            (I::Addme, 0x7d23_01d4),
        ],
    );
    forms([g(3), g(9), index(5)], &[(I::Srawi, 0x7d23_2e70)]);
}

#[test]
fn control_and_state() {
    let bo = O::BranchOptions(p::BranchOptions::new(20).unwrap());
    let segment = O::SegmentRegister(p::SegmentRegister::new(6).unwrap());
    let link = O::SpecialPurposeRegister(p::SpecialPurposeRegister::Link);
    forms(
        [bo, bit(17), O::BranchTarget(0x1484)],
        &[(I::Bc, 0x4291_1484)],
    );
    forms(
        [bo, bit(17)],
        &[(I::Bclr, 0x4e91_0020), (I::Bcctr, 0x4e91_0420)],
    );
    forms([O::BranchTarget(0x48d14)], &[(I::B, 0x4804_8d14)]);
    forms(
        [],
        &[
            (I::Sc, 0x4400_0002),
            (I::Rfi, 0x4c00_0064),
            (I::Isync, 0x4c00_012c),
            (I::Tlbsync, 0x7c00_046c),
            (I::Sync, 0x7c00_04ac),
            (I::Eieio, 0x7c00_06ac),
        ],
    );
    forms(
        [field(6), field(3)],
        &[(I::Mcrf, 0x4f0c_0000), (I::Mcrfs, 0xff0c_0080)],
    );
    forms(
        [bit(9), bit(3), bit(5)],
        &[
            (I::Crnor, 0x4d23_2842),
            (I::Crandc, 0x4d23_2902),
            (I::Crxor, 0x4d23_2982),
            (I::Crnand, 0x4d23_29c2),
            (I::Crand, 0x4d23_2a02),
            (I::Creqv, 0x4d23_2a42),
            (I::Crorc, 0x4d23_2b42),
            (I::Cror, 0x4d23_2b82),
        ],
    );
    forms(
        [g(9)],
        &[
            (I::Mfcr, 0x7d20_0026),
            (I::Mfmsr, 0x7d20_00a6),
            (I::Mtmsr, 0x7d20_0124),
        ],
    );
    forms([g(9), link], &[(I::Mfspr, 0x7d28_02a6)]);
    forms([link, g(9)], &[(I::Mtspr, 0x7d28_03a6)]);
    forms(
        [g(9), O::TimeBaseRegister(p::TimeBaseRegister::Lower)],
        &[(I::Mftb, 0x7d2c_42e6)],
    );
    forms(
        [
            O::ConditionRegisterMask(p::ConditionRegisterMask::new(0x5b)),
            g(9),
        ],
        &[(I::Mtcrf, 0x7d25_b120)],
    );
    forms([segment, g(9)], &[(I::Mtsr, 0x7d26_01a4)]);
    forms([g(9), segment], &[(I::Mfsr, 0x7d26_04a6)]);
    forms(
        [g(9), g(5)],
        &[(I::Mtsrin, 0x7d20_29e4), (I::Mfsrin, 0x7d20_2d26)],
    );
    forms([g(5)], &[(I::Tlbie, 0x7c00_2a64)]);
    forms([field(6)], &[(I::Mcrxr, 0x7f00_0400)]);
    forms(
        [bit(9)],
        &[(I::Mtfsb1, 0xfd20_004c), (I::Mtfsb0, 0xfd20_008c)],
    );
    forms(
        [
            field(6),
            O::FpscrImmediate(p::FpscrImmediate::new(6).unwrap()),
        ],
        &[(I::Mtfsfi, 0xff00_610c)],
    );
    forms([f(9)], &[(I::Mffs, 0xfd20_048e)]);
    forms(
        [O::FpscrFieldMask(p::FpscrFieldMask::new(0x5b)), f(5)],
        &[(I::Mtfsf, 0xfcb6_2d8e)],
    );
}

#[path = "../powerpc/spr.rs"]
mod spr;

#[test]
fn special_register_halves_and_access_directions() {
    for selector in 0..1024 {
        for xo in [339, 371, 467] {
            spr::verify(9, selector, xo);
        }
    }
}

#[test]
fn quantization_and_signed_displacement_do_not_overlap() {
    use p::PairedSingleWidth::{Pair, Single};
    for (w, width) in [(0, Pair), (1, Single)] {
        let width = O::PairedSingleWidth(width);
        for i in 0..8u32 {
            let quant = O::QuantizationRegister(p::QuantizationRegister::new(i as u8).unwrap());
            let fields = 9 << 21 | 3 << 16;
            let indexed = 0x1000_0000 | fields | 5 << 11 | w << 10 | i << 7;
            forms(
                [f(9), g(3), g(5), width, quant],
                &[
                    (I::PsqLx, indexed | 12),
                    (I::PsqStx, indexed | 14),
                    (I::PsqLux, indexed | 76),
                    (I::PsqStux, indexed | 78),
                ],
            );
            for d in [-2048i16, -129, -1, 0, 1, 128, 2047] {
                let raw = fields | w << 15 | i << 12 | (d as u32 & 4095);
                forms(
                    [f(9), O::SignedImmediate(d), g(3), width, quant],
                    &[
                        (I::PsqL, 56 << 26 | raw),
                        (I::PsqLu, 57 << 26 | raw),
                        (I::PsqSt, 60 << 26 | raw),
                        (I::PsqStu, 61 << 26 | raw),
                    ],
                );
            }
        }
    }
}
