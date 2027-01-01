//! Single-flag branches. Read only the selected incoming bit. A branch
//! outcome is an observation of the fixed point and never prunes the graph.
use crate::RegisterAnalysis;

fn test(value: Option<u32>, set: bool) -> Option<bool> {
    match value? {
        0 => Some(!set),
        1 => Some(set),
        _ => None,
    }
}

// SH-1/SH-2 §6, SH-4 §9. Each caller supplies the physical operand bank.
#[cfg(any(feature = "sh2-core", feature = "sh4-core"))]
macro_rules! superh {
    ($isa:ident, $producer:ident, $branch:ident, $($cpu:ident),+) => {
        pub(super) fn $producer(
            i: &::$isa::Instruction,
            reg: impl Fn(::$isa::Register) -> Option<u32>,
        ) -> Option<u32> {
            use ::$isa::{Instruction::*, Register};
            Some(u32::from(match *i {
                CmpEq { rn, rm } => reg(rn)? == reg(rm)?,
                CmpGe { rn, rm } => (reg(rn)? as i32) >= reg(rm)? as i32,
                CmpGt { rn, rm } => (reg(rn)? as i32) > reg(rm)? as i32,
                CmpHs { rn, rm } => reg(rn)? >= reg(rm)?,
                CmpHi { rn, rm } => reg(rn)? > reg(rm)?,
                CmpPl { rn } => (reg(rn)? as i32) > 0,
                CmpPz { rn } => (reg(rn)? as i32) >= 0,
                CmpStr { rn, rm } => (reg(rn)? ^ reg(rm)?).to_le_bytes().contains(&0),
                CmpEqImm { imm } => (reg(Register::R0)? as i32) == i32::from(imm),
                Tst { rn, rm } => reg(rn)? & reg(rm)? == 0,
                TstImm { imm } => reg(Register::R0)? & u32::from(imm) == 0,
                SetT => true,
                ClrT => false,
                _ => return None,
            }))
        }

        pub(crate) fn $branch(i: &::$isa::Instruction, t: Option<u32>) -> Option<bool> {
            use ::$isa::Instruction::*;
            match i {
                Bt { .. } | Bts { .. } => test(t, true),
                Bf { .. } | Bfs { .. } => test(t, false),
                _ => None,
            }
        }

        $(
            impl RegisterAnalysis<::$isa::$cpu> {
                /// Decision for BT, BF, BT/S or BF/S at this graph index.
                /// Track SR.T and the producer's operands. The branch samples
                /// T before any slot. Unknown inputs, other instructions and
                /// invalid indices return `None`. Both graph edges remain.
                pub fn branch_taken(&self, index: usize) -> Option<bool> {
                    use ::$isa::{Location, SrField};
                    let t = self.before(index, &Location::SrField(SrField::T))?.constant;
                    $branch(self.retained_instruction(index)?, t)
                }
            }
        )+
    };
}

#[cfg(feature = "sh2-core")]
superh!(sh2, sh2_t, sh2_taken, Sh2);
#[cfg(feature = "sh4-core")]
superh!(
    sh4, sh4_t, sh4_taken, Sh4Pr0Sz0, Sh4Pr0Sz1, Sh4Pr1Sz0, Sh4Pr1Sz1
);

// MOS CMP/CPX/CPY and WDC table 5-5. Carry means no borrow. The sign
// bit is selected at M or X width, independently of the carry input.
#[cfg(any(feature = "rp2a03", feature = "w65c816", feature = "huc6280"))]
macro_rules! mos {
    ($isa:ident, $result:ident, $branch:ident, $mnemonic:expr, $($cpu:ident),+) => {
        pub(super) fn $result(
            flag: ::$isa::StatusLocation, left: u32, right: u32, sign: u32,
        ) -> Option<u32> {
            use ::$isa::StatusLocation::*;
            Some(u32::from(match flag {
                Negative => left.wrapping_sub(right) & sign != 0,
                Zero => left == right,
                Carry => left >= right,
                _ => return None,
            }))
        }

        pub(crate) fn $branch(
            op: ::$isa::Mnemonic, read: impl Fn(::$isa::StatusLocation) -> Option<u32>,
        ) -> Option<bool> {
            use ::$isa::{Mnemonic::*, StatusLocation::*};
            match op {
                Bpl | Bmi => test(read(Negative), op == Bmi),
                Bvc | Bvs => test(read(Overflow), op == Bvs),
                Bcc | Bcs => test(read(Carry), op == Bcs),
                Bne | Beq => test(read(Zero), op == Beq),
                _ => None,
            }
        }

        $(
            impl RegisterAnalysis<::$isa::$cpu> {
                /// Decision for a conditional N/V/C/Z branch at this graph
                /// index. Track its flag and the producer's operands. Unknown
                /// inputs, other instructions and invalid indices return
                /// `None`. Both graph edges remain.
                pub fn branch_taken(&self, index: usize) -> Option<bool> {
                    let op = $mnemonic(self.retained_instruction(index)?);
                    $branch(op, |f| self.before(index, &::$isa::Location::Status(f))?.constant)
                }
            }
        )+
    };
}

#[cfg(feature = "huc6280")]
mos!(
    huc6280,
    hu_cmp,
    hu_taken,
    |i: &::huc6280::Instruction| i.mnemonic(),
    HuC6280
);
#[cfg(feature = "rp2a03")]
mos!(
    rp2a03,
    rp_cmp,
    rp_taken,
    |i: &::rp2a03::Instruction| i.mnemonic(),
    Rp2A03
);
#[cfg(feature = "w65c816")]
mos!(
    w65c816,
    wdc_cmp,
    wdc_taken,
    |i: &::w65c816::Instruction| i.mnemonic,
    W65C816M8X8,
    W65C816M8X16,
    W65C816M16X8,
    W65C816M16X16
);
