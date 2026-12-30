//! EE Core Instruction Set Manual v6.0. Scalar destinations occupy
//! GPR[63..0]. Packed writes invalidate every intersecting half.
use super::{
    CopyMode,
    Data::{Load, Store},
    Machine, Op, gprs,
};
use crate::{
    RegisterProfile,
    profiles::r5900::{lane, view},
};
use r5900::{
    AnalysisPoint, GeneralRegister as R, Instruction as I, InstructionForm as F, Location as L,
    Operands as O, R5900,
};
use typed_isa_core::PathStep;

gprs!(R, true);

impl Machine for R5900 {
    type Reg = R;
    fn point(address: u32) -> AnalysisPoint {
        AnalysisPoint::new(address)
    }
    fn operation(i: &I) -> Option<Op<R>> {
        Some(match (i.form(), i.operands()) {
            (F::Jal, O::Jump { .. }) => Op::Call(None),
            (_, O::JumpRegister { source, link }) => return Op::jump(*source, *link),
            (F::Bgezal | F::Bgezall | F::Bltzal | F::Bltzall, _) => return None,
            (
                op,
                O::MemoryGeneral {
                    register,
                    base: R::SP,
                    offset,
                },
            ) => Op::Memory(
                match op {
                    F::Lb => Load(1, true),
                    F::Lbu => Load(1, false),
                    F::Lh => Load(2, true),
                    F::Lhu => Load(2, false),
                    F::Lw => Load(4, true),
                    F::Lwu => Load(4, false),
                    F::Ld => Load(8, false),
                    F::Lq => Load(16, false),
                    F::Sb => Store(1),
                    F::Sh => Store(2),
                    F::Sw => Store(4),
                    F::Sd => Store(8),
                    F::Sq => Store(16),
                    _ => return None,
                },
                *register,
                *offset,
            ),
            (
                op @ (F::Addiu | F::Daddiu),
                O::SignedImmediate {
                    destination,
                    source,
                    immediate,
                },
            ) => Op::add(*destination, *source, *immediate, op == F::Addiu),
            (
                F::Ori,
                O::UnsignedImmediate {
                    destination,
                    source,
                    immediate,
                },
            ) => Op::Or(*destination, *source, *immediate),
            (
                op @ (F::Or | F::Daddu | F::Addu | F::Por),
                O::ThreeGeneral {
                    destination,
                    left,
                    right,
                },
            ) => Op::copy(
                *destination,
                *left,
                *right,
                match op {
                    F::Addu => CopyMode::Word,
                    F::Por => CopyMode::Packed,
                    _ => CopyMode::Scalar,
                },
            ),
            (
                F::Sll,
                O::ShiftImmediate {
                    destination,
                    source,
                    amount,
                },
            ) if amount.value() == 0 => Op::Copy(*destination, *source, CopyMode::SignExtend),
            (F::J, O::Jump { .. })
            | (
                _,
                O::BranchTwo { .. }
                | O::BranchOne { .. }
                | O::ThreeGeneral { .. }
                | O::TwoGeneral { .. }
                | O::GeneralPair { .. }
                | O::GeneralDestination { .. }
                | O::GeneralSource { .. }
                | O::SignedImmediate { .. }
                | O::UnsignedImmediate { .. }
                | O::LoadUpper { .. }
                | O::ShiftImmediate { .. }
                | O::ShiftVariable { .. }
                | O::Multiply { .. }
                | O::Sync { .. },
            ) => Op::Plain,
            _ => return None,
        })
    }
    fn gpr(l: &L) -> Option<(R, u8, u8)> {
        if let L::General(s) = l {
            Some((s.register, s.byte_offset, s.byte_len))
        } else {
            None
        }
    }
    fn fold(step: &PathStep<'_, Self>, r: R, read: impl Fn(R) -> Option<u64>) -> Option<u64> {
        let part = |upper| {
            Self::constant(step.instruction, step.point, &lane(r, upper), |l| {
                let (r, high) = view(l)?;
                let bits = read(r)?;
                Some(if high {
                    (bits >> 32) as u32
                } else {
                    bits as u32
                })
            })
        };
        Some(u64::from(part(false)?) | (u64::from(part(true)?) << 32))
    }
}
