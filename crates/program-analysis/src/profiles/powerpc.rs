//! IBM Gekko and PowerPC 750CL, integer arithmetic and update forms.
//! Registers are read before any write of the instruction. The instruction
//! semantics decide whether an actual, unconditional definition exists.
use crate::{RegisterProfile, RegisterValue};
use ::powerpc_gekko_750cl::{
    AnalysisPoint, Instruction, InstructionForm as F, IntegerExceptionField, Location as L,
    MemoryAddress, Operand as O, PowerPc750Cl, PowerPcGekko, SpecialPurposeRegister as Spr,
};
use RegisterValue::{Constant, Unknown};

type Value = RegisterValue<L>;
pub(crate) const BYTE_COUNT: L = L::IntegerExceptionField(IntegerExceptionField::StringByteCount);

// RA=0 suppresses the base. RB=0, in contrast, still reads GPR0.
pub(crate) fn effective(address: MemoryAddress, read: impl Fn(&L) -> Value) -> Value {
    let reg = |r| read(&L::GeneralRegister(r));
    match address {
        MemoryAddress::BaseOffset { base, offset } => {
            base.map_or(Constant(0), reg).add_signed(i32::from(offset))
        }
        MemoryAddress::BaseIndex { base, index } => base.map_or(Constant(0), reg).plus(reg(index)),
        MemoryAddress::EvictedCacheBlock { .. } => Unknown,
    }
}

fn update(i: &Instruction, out: L) -> Option<MemoryAddress> {
    use F::*;
    use O::{GeneralRegister as R, MemoryOffset, SignedImmediate};
    let (base, address) = match (i.form(), i.operands()) {
        (
            Lbzu | Lhau | Lhzu | Lwzu | Stbu | Sthu | Stwu | Lfsu | Lfdu | Stfsu | Stfdu | PsqLu
            | PsqStu,
            &[_, MemoryOffset(offset) | SignedImmediate(offset), R(r), ..],
        ) => (
            r,
            MemoryAddress::BaseOffset {
                base: Some(r),
                offset,
            },
        ),
        (
            Lbzux | Lhaux | Lhzux | Lwzux | Stbux | Sthux | Stwux | Lfsux | Lfdux | Stfsux | Stfdux
            | PsqLux | PsqStux,
            &[_, R(r), R(index), ..],
        ) => (
            r,
            MemoryAddress::BaseIndex {
                base: Some(r),
                index,
            },
        ),
        _ => return None,
    };
    (out == L::GeneralRegister(base)).then_some(address)
}

pub(crate) fn fits(l: &L, n: u32) -> bool {
    match *l {
        L::ConditionBit(_) => n <= 1,
        BYTE_COUNT => n <= 127,
        _ => true,
    }
}

fn value(i: &Instruction, pc: u32, out: L, read: impl Fn(&L) -> Value) -> Value {
    use O::{
        GeneralRegister as R, SignedImmediate, SpecialPurposeRegister as S, UnsignedImmediate,
    };
    let reg = |r| read(&L::GeneralRegister(r));
    match (i.form(), i.operands(), out) {
        (F::Mtspr, &[S(spr), R(src)], _) => {
            // Do not claim an exact whole-register result when the source
            // sets reserved bits. A separate XER byte-count view is exact.
            let known = |mask: u32| reg(src).constant().filter(|v| v & !mask == 0).into();
            match out {
                L::SpecialPurposeRegister(r @ (Spr::Link | Spr::Count)) if spr == r => reg(src),
                L::SpecialPurposeRegister(Spr::Xer) if spr == Spr::Xer => known(0xe000_007f),
                L::QuantizationRegister(q) if spr.selector() == 912 + u16::from(q.value()) => {
                    known(0x3f07_3f07)
                }
                _ => Unknown,
            }
        }
        (F::Mfspr, &[R(d), S(r @ (Spr::Link | Spr::Count))], L::GeneralRegister(rd)) if d == rd => {
            read(&L::SpecialPurposeRegister(r))
        }
        (F::B | F::Bc | F::Bcctr | F::Bclr, _, L::SpecialPurposeRegister(Spr::Link))
            if i.modifiers().link =>
        {
            Constant(pc.wrapping_add(4))
        }
        (F::Bc | F::Bclr, &[O::BranchOptions(bo), ..], L::SpecialPurposeRegister(Spr::Count))
            if bo.value() & 4 == 0 =>
        {
            read(&out).add_signed(-1)
        }
        (
            op @ (F::Addi | F::Addis | F::Addic | F::Addic_),
            &[R(d), R(a), SignedImmediate(n)],
            L::GeneralRegister(rd),
        ) if d == rd => {
            let x = if a.value() == 0 && matches!(op, F::Addi | F::Addis) {
                Constant(0)
            } else {
                reg(a)
            };
            let shift = if op == F::Addis { 16 } else { 0 };
            x.add_signed(i32::from(n) << shift)
        }
        (op @ (F::Ori | F::Oris), &[R(d), R(s), UnsignedImmediate(n)], L::GeneralRegister(rd))
            if d == rd =>
        {
            if n == 0 {
                return reg(s);
            }
            let shift = if op == F::Oris { 16 } else { 0 };
            reg(s)
                .constant()
                .map(|v| v | (u32::from(n) << shift))
                .into()
        }
        (F::Add, &[R(d), R(a), R(b)], L::GeneralRegister(rd)) if d == rd => reg(a).plus(reg(b)),
        (F::Or, &[R(d), R(a), R(b)], L::GeneralRegister(rd)) if d == rd && a == b => reg(a),
        // A plain load may overwrite its own base. Only the update forms
        // above define a GPR from the address itself.
        _ => update(i, out).map_or(Unknown, |address| effective(address, read)),
    }
}

macro_rules! registers {
    ($profile:ty) => {
        impl RegisterProfile for $profile {
            inline_encoding!();

            const RETAIN_INSTRUCTIONS: bool = true;

            fn tracks(l: &L) -> bool {
                matches!(
                    *l,
                    L::GeneralRegister(_) | L::QuantizationRegister(_) | L::ConditionBit(_) | BYTE_COUNT
                        | L::SpecialPurposeRegister(Spr::Xer | Spr::Link | Spr::Count)
                )
            }

            fn entry_base(l: &L) -> bool {
                matches!(l, L::GeneralRegister(_))
            }

            fn accepts_input(_: &AnalysisPoint, l: &L, v: u32) -> bool {
                Self::tracks(l) && fits(l, v)
            }

            fn constant(
                i: &Instruction,
                at: &AnalysisPoint,
                l: &L,
                read: impl Fn(&L) -> Option<u32>,
            ) -> Option<u32> {
                value(i, at.location, *l, |l| read(l).into()).constant()
            }

            fn overlapping_constant(
                i: &Instruction,
                _: &AnalysisPoint,
                l: &L,
                written: &L,
                read: impl Fn(&L) -> Option<u32>,
            ) -> Option<u32> {
                if *l == BYTE_COUNT && *written == L::SpecialPurposeRegister(Spr::Xer)
                    && let (F::Mtspr, &[O::SpecialPurposeRegister(Spr::Xer), O::GeneralRegister(s)]) =
                        (i.form(), i.operands())
                {
                    return Some(read(&L::GeneralRegister(s))? & 127);
                }
                None
            }

            fn value(
                i: &Instruction,
                at: &AnalysisPoint,
                l: &L,
                read: impl Fn(&L) -> Value,
            ) -> Value {
                value(i, at.location, *l, read)
            }
        }
    };
}

registers!(PowerPcGekko);
registers!(PowerPc750Cl);
