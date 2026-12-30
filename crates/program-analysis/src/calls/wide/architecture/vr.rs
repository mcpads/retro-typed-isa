//! NEC VR43xx U10504EJ7V0UM00 ch. 16. Both FR settings use the same
//! integer convention. Exclude coprocessor, cache and linked/atomic forms.
use super::{
    CopyMode,
    Data::{Load, Store},
    Machine, Op, gprs,
};
use crate::{
    RegisterProfile,
    profiles::vr4300::{extend, project},
};
use typed_isa_core::PathStep;
use vr4300::{
    AnalysisPoint, GeneralRegister as R, ImmediateArithmeticOperation as Imm, Instruction as I,
    Location as L, LogicalImmediateOperation as Logic, MemoryOperation as M,
    ThreeRegisterOperation as Reg, Vr4300Fr0, Vr4300Fr1,
};

gprs!(R, false);

fn operation(i: &I) -> Option<Op<R>> {
    Some(match *i {
        I::Jump { link: true, .. } => Op::Call(None),
        I::JumpRegister { link, target } => return Op::jump(target, link),
        I::Memory {
            operation,
            register,
            base: R::SP,
            offset,
        } => Op::Memory(
            match operation {
                M::LoadByte => Load(1, true),
                M::LoadByteUnsigned => Load(1, false),
                M::LoadHalfword => Load(2, true),
                M::LoadHalfwordUnsigned => Load(2, false),
                M::LoadWord => Load(4, true),
                M::LoadWordUnsigned => Load(4, false),
                M::LoadDoubleword => Load(8, false),
                M::StoreByte => Store(1),
                M::StoreHalfword => Store(2),
                M::StoreWord => Store(4),
                M::StoreDoubleword => Store(8),
                _ => return None,
            },
            register,
            offset,
        ),
        I::ImmediateArithmetic {
            operation: op @ (Imm::AddUnsigned | Imm::DoublewordAddUnsigned),
            destination,
            source,
            immediate,
        } => Op::add(destination, source, immediate, op == Imm::AddUnsigned),
        I::LogicalImmediate {
            operation: Logic::Or,
            destination,
            source,
            immediate,
        } => Op::Or(destination, source, immediate),
        I::ThreeRegister {
            operation: op @ (Reg::Or | Reg::DoublewordAddUnsigned | Reg::AddUnsigned),
            destination,
            left,
            right,
        } => Op::copy(
            destination,
            left,
            right,
            if op == Reg::AddUnsigned {
                CopyMode::Word
            } else {
                CopyMode::Scalar
            },
        ),
        I::ShiftImmediate {
            operation: vr4300::ShiftOperation::LeftLogical,
            amount: 0,
            destination,
            source,
        } => Op::Copy(destination, source, CopyMode::SignExtend),
        I::SignBranch { link: false, .. }
        | I::EqualityBranch { .. }
        | I::Jump { link: false, .. }
        | I::ThreeRegister { .. }
        | I::ImmediateArithmetic { .. }
        | I::LogicalImmediate { .. }
        | I::LoadUpperImmediate { .. }
        | I::ShiftImmediate { .. }
        | I::ShiftVariable { .. }
        | I::MultiplyDivide { .. }
        | I::MoveFromSpecial { .. }
        | I::MoveToSpecial { .. }
        | I::Synchronize => Op::Plain,
        _ => return None,
    })
}

macro_rules! implement {
    ($cpu:ty) => {
        impl Machine for $cpu {
            type Reg = R;
            fn point(address: u64) -> AnalysisPoint {
                AnalysisPoint::new(address)
            }
            fn operation(i: &I) -> Option<Op<R>> {
                operation(i)
            }
            fn gpr(l: &L) -> Option<(R, u8, u8)> {
                if let L::GeneralRegister(r) = l {
                    Some((*r, 0, 8))
                } else {
                    None
                }
            }
            fn fold(
                step: &PathStep<'_, Self>,
                r: R,
                read: impl Fn(R) -> Option<u64>,
            ) -> Option<u64> {
                Self::constant(step.instruction, step.point, &L::GeneralRegister(r), |l| {
                    let (r, _, _) = Self::gpr(l)?;
                    project(read(r)?)
                })
                .map(extend)
            }
        }
    };
}
implement!(Vr4300Fr0);
implement!(Vr4300Fr1);
