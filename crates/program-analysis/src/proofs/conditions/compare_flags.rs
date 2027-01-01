//! Observe production RegisterProfile transfers and the selectors used
//! by branch_taken. Full graph composition is checked by the Lean rows.
use crate::{RegisterProfile, profiles::compare_flags::*};

#[cfg(any(feature = "huc6280", feature = "rp2a03", feature = "w65c816"))]
macro_rules! mos {
    ($isa:ident, $cpu:ty, $taken:ident, $at:expr, $op:expr, $reg:expr, $a:expr, $b:expr, $half:expr) => {{
        use crate::proofs::conditions::{C, N, V, Z, consensus};
        use $isa::{Location, Mnemonic::*, StatusLocation::*};
        let mask: u8 = kani::any();
        let v: bool = kani::any();
        let (branch, plane) = [
            (Bpl, !N),
            (Bmi, N),
            (Bvc, !V),
            (Bvs, V),
            (Bcc, !C),
            (Bcs, C),
            (Bne, !Z),
            (Beq, Z),
        ][kani::any::<usize>() & 7];
        let keep = |bit: u8, b: bool| (mask & bit != 0).then_some(b);
        // Exact mathematical difference (never overflows i32).
        let d = i32::from($a) - i32::from($b);
        let n = (-$half..0).contains(&d) || d >= $half;
        let expected = consensus(
            plane,
            keep(8, n),
            keep(4, d == 0),
            keep(2, d >= 0),
            keep(1, v),
        );
        let actual = $taken(branch, |flag| {
            let bit = match flag {
                Negative => 8,
                Zero => 4,
                Carry => 2,
                Overflow => return keep(1, v).map(u32::from),
                _ => panic!("unexpected branch input"),
            };
            if mask & bit == 0 {
                return None;
            }
            <$cpu>::constant(&$op, &$at, &Location::Status(flag), |l| {
                (*l == Location::Register($reg)).then_some(u32::from($a))
            })
        });
        assert_eq!(actual, expected);
    }};
}

#[cfg(feature = "huc6280")]
#[kani::proof]
fn huc6280_compare() {
    use huc6280::{AnalysisPoint, HuC6280, Instruction, Operand, RegisterLocation::*, TState};
    let a: u8 = kani::any();
    let b: u8 = kani::any();
    let (opcode, reg) = match kani::any::<u8>() {
        0 => (0xc9, Accumulator),
        1 => (0xe0, X),
        _ => (0xc0, Y),
    };
    let op = Instruction::from_opcode(opcode, Operand::Byte(b)).unwrap();
    let at = AnalysisPoint::new(0, TState::Clear);
    mos!(huc6280, HuC6280, hu_taken, at, op, reg, a, b, 128);
}

#[cfg(feature = "rp2a03")]
#[kani::proof]
fn rp_compare() {
    use rp2a03::{Instruction, Operand, RegisterLocation::*, Rp2A03};
    let a: u8 = kani::any();
    let b: u8 = kani::any();
    let (opcode, reg) = match kani::any::<u8>() {
        0 => (0xc9, Accumulator),
        1 => (0xe0, X),
        _ => (0xc0, Y),
    };
    let op = Instruction::from_opcode(opcode, Operand::Byte(b)).unwrap();
    mos!(rp2a03, Rp2A03, rp_taken, 0, op, reg, a, b, 128);
}

#[cfg(feature = "w65c816")]
macro_rules! wdc {
    ($name:ident, $cpu:ty, $mode:expr, $m8:expr, $x8:expr) => {
        #[kani::proof]
        fn $name() {
            use w65c816::{
                AccumulatorView::*, AddressingMode::Immediate, AnalysisPoint, CodeLocation,
                Instruction, Mnemonic, Operand, RegisterLocation::*, Width::*,
            };
            let at = AnalysisPoint::new(CodeLocation::new(0, 0), $mode);
            let index = if $x8 { Eight } else { Sixteen };
            let (cmp, reg, byte) = match kani::any::<u8>() {
                0 => (
                    Mnemonic::Cmp,
                    Accumulator(if $m8 { Low } else { Full }),
                    $m8,
                ),
                1 => (Mnemonic::Cpx, X(index), $x8),
                _ => (Mnemonic::Cpy, Y(index), $x8),
            };
            let (a, b): (u16, u16) = (kani::any(), kani::any());
            let (a, b, operand, half) = if byte {
                (a % 256, b % 256, Operand::Byte(b as u8), 128)
            } else {
                (a, b, Operand::Word(b), 32768)
            };
            let op = Instruction::new(cmp, Immediate, operand);
            mos!(w65c816, $cpu, wdc_taken, at, op, reg, a, b, half);
        }
    };
}
#[cfg(feature = "w65c816")]
mod wdc_modes {
    use super::*;
    use w65c816::{CpuMode, W65C816M8X8, W65C816M8X16, W65C816M16X8, W65C816M16X16};
    wdc!(emulation, W65C816M8X8, CpuMode::Emulation, true, true);
    wdc!(m8x8, W65C816M8X8, CpuMode::NATIVE_M8_X8, true, true);
    wdc!(m8x16, W65C816M8X16, CpuMode::NATIVE_M8_X16, true, false);
    wdc!(m16x8, W65C816M16X8, CpuMode::NATIVE_M16_X8, false, true);
    wdc!(m16x16, W65C816M16X16, CpuMode::NATIVE_M16_X16, false, false);
}

#[cfg(any(feature = "sh2-core", feature = "sh4-core"))]
macro_rules! sh {
    ($isa:ident, $cpu:ty, $taken:ident, $at:expr, $reg:expr) => {{
        use $isa::{Instruction::*, Location, Register, SrField};
        let x: u32 = kani::any();
        let y: u32 = kani::any();
        let imm: u8 = kani::any();
        let (rn, rm) = (Register::R0, Register::R1);
        // Bias maps signed order to unsigned order without casting.
        let (sx, sy) = (x ^ 0x8000_0000, y ^ 0x8000_0000);
        let lane = |mask: u32| x & mask == y & mask;
        let (producer, expected) = match kani::any::<u8>() {
            0 => (CmpEq { rn, rm }, x == y),
            1 => (CmpGe { rn, rm }, sx >= sy),
            2 => (CmpGt { rn, rm }, sx > sy),
            3 => (CmpHi { rn, rm }, y < x),
            4 => (CmpHs { rn, rm }, y <= x),
            5 => (CmpPl { rn }, sx > 0x8000_0000),
            6 => (CmpPz { rn }, sx >= 0x8000_0000),
            7 => (
                CmpStr { rn, rm },
                lane(0xff) || lane(0xff00) || lane(0xff0000) || lane(0xff000000),
            ),
            8 => (
                CmpEqImm { imm: imm as i8 },
                x as u8 == imm && x >> 8 == if imm < 128 { 0 } else { 0xffffff },
            ),
            9 => (Tst { rn, rm }, x & !y == x),
            10 => (TstImm { imm }, x as u8 & imm == 0),
            11 => (SetT, true),
            _ => (ClrT, false),
        };
        let t = <$cpu>::constant(&producer, &$at, &Location::SrField(SrField::T), |l| {
            if *l == $reg(rn) {
                Some(x)
            } else if *l == $reg(rm) {
                Some(y)
            } else {
                None
            }
        });
        assert_eq!(t, Some(u32::from(expected)));
        let disp = kani::any();
        let (branch, goes) = match kani::any::<u8>() & 3 {
            0 => (Bt { disp }, expected),
            1 => (Bf { disp }, !expected),
            2 => (Bts { disp }, expected),
            _ => (Bfs { disp }, !expected),
        };
        assert_eq!($taken(&branch, t), Some(goes));
        assert_eq!($taken(&branch, None), None);
    }};
}

#[cfg(feature = "sh2-core")]
#[kani::proof]
#[kani::unwind(5)]
fn sh2_compare() {
    sh!(sh2, sh2::Sh2, sh2_taken, 0, sh2::Location::Register);
}

#[cfg(feature = "sh4-core")]
#[kani::proof]
#[kani::unwind(5)]
fn sh4_compare() {
    use sh4::{
        AnalysisPoint, BankedRegister, FloatBank, GeneralRegisterBank::*, GeneralRegisterLocation,
        Register, Sh4Pr0Sz0,
    };
    let bank = if kani::any() { Primary } else { Banked };
    let at = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(0, bank, FloatBank::Primary);
    // The expected physical inputs must not call the bank resolver under test.
    let reg = |r: Register| {
        sh4::Location::General(if bank == Primary {
            GeneralRegisterLocation::Primary(r)
        } else {
            GeneralRegisterLocation::Banked(BankedRegister::new(r.index()).unwrap())
        })
    };
    sh!(sh4, Sh4Pr0Sz0, sh4_taken, at, reg);
}
