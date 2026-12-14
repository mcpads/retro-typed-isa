//! ARM DDI 0029E, Thumb instruction set, and ARM DDI 0100I.
//! ARMv5TE-only forms keep their profile effects without additional folding.
use crate::{RegisterProfile, RegisterValue};
use RegisterValue::{Constant, Unknown};
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiThumb, Location, LowRegister, Reference, Register, RegisterBank,
    RegisterLocation, ShiftKind, ThumbAddOperand, ThumbHighOperation, ThumbImmediateOperation,
    ThumbInstruction as I,
};
use arm946e_s::{Arm946EsThumb, ThumbInstruction as V5};
use std::collections::BTreeMap;
use typed_isa_core::{AccessOccurrence, ProfileSemantics, ReferenceKind, StaticReference};

fn tracked(l: &Location) -> bool {
    use RegisterLocation::*;
    let Location::Register(r) = *l else {
        return false;
    };
    match r {
        Unbanked(r) => r.index() <= 7,
        High {
            register,
            bank: RegisterBank::Fiq | RegisterBank::UserSystem,
        } => (8..=12).contains(&register.index()),
        Banked { register, .. } => matches!(register, Register::SP | Register::LINK),
        _ => false,
    }
}

trait Inherited {
    fn inherited(&self) -> Option<&I>;
}

impl Inherited for I {
    fn inherited(&self) -> Option<&I> {
        Some(self)
    }
}

impl Inherited for V5 {
    fn inherited(&self) -> Option<&I> {
        if let Self::Armv4T(i) = self {
            Some(i)
        } else {
            None
        }
    }
}

fn fold(
    i: &impl Inherited,
    at: &AnalysisPoint,
    dest: &Location,
    read: impl Fn(&Location) -> RegisterValue<Location>,
) -> RegisterValue<Location> {
    use I::*;
    let Some(i) = i.inherited() else {
        return Unknown;
    };
    let reg = |r| read(&Location::Register(at.register_location(r)));
    let low = |r: LowRegister| reg(r.as_register());
    let delta = |subtract, n: i32| if subtract { -n } else { n };
    match *i {
        Immediate {
            operation,
            register,
            immediate,
        } => match operation {
            ThumbImmediateOperation::Move => Constant(u32::from(immediate)),
            ThumbImmediateOperation::Add => low(register).add_signed(i32::from(immediate)),
            ThumbImmediateOperation::Subtract => low(register).add_signed(-i32::from(immediate)),
            ThumbImmediateOperation::Compare => Unknown,
        },
        HighRegister {
            operation,
            destination,
            source,
        } => match operation {
            ThumbHighOperation::Move => reg(source),
            ThumbHighOperation::Add => reg(destination).plus(reg(source)),
            ThumbHighOperation::Compare => Unknown,
        },
        AddSubtract {
            source,
            subtract,
            operand,
            ..
        } => {
            let rhs = match operand {
                ThumbAddOperand::Immediate(n) => Constant(u32::from(n)),
                ThumbAddOperand::Register(r) => low(r),
            };
            if subtract {
                rhs.constant()
                    .map_or(Unknown, |n| low(source).add_signed(n.wrapping_neg() as i32))
            } else {
                low(source).plus(rhs)
            }
        }
        ShiftImmediate {
            kind,
            source,
            amount,
            ..
        } => match kind {
            ShiftKind::LogicalLeft => low(source).left(amount),
            ShiftKind::LogicalRight if amount == 32 => Constant(0),
            ShiftKind::LogicalRight => low(source).right(amount),
            ShiftKind::ArithmeticRight => low(source)
                .constant()
                .map(|n| ((n as i32) >> amount.min(31)) as u32)
                .into(),
            ShiftKind::RotateRight => Unknown,
        },
        LoadAddress {
            from_sp, offset, ..
        } => {
            let base = if from_sp {
                reg(Register::SP)
            } else {
                Constant(at.location.wrapping_add(4) & !3)
            };
            base.add_signed(i32::from(offset))
        }
        AddStackPointer { subtract, offset } => {
            reg(Register::SP).add_signed(delta(subtract, i32::from(offset)))
        }
        Push { registers, link } => reg(Register::SP)
            .add_signed(-4 * (registers.bits().count_ones() as i32 + i32::from(link))),
        Pop {
            registers,
            program_counter,
        } if *dest == Location::Register(at.register_location(Register::SP)) => reg(Register::SP)
            .add_signed(4 * (registers.bits().count_ones() as i32 + i32::from(program_counter))),
        BranchLink { .. } => Constant(at.location.wrapping_add(4) | 1),
        _ => Unknown,
    }
}

macro_rules! thumb {
    ($cpu:ty) => {
        impl RegisterProfile for $cpu {
            fn tracks(l: &Location) -> bool {
                tracked(l)
            }
            fn entry_base(l: &Location) -> bool {
                tracked(l)
            }
            fn constant(
                i: &Self::Instruction,
                at: &AnalysisPoint,
                dest: &Location,
                read: impl Fn(&Location) -> Option<u32>,
            ) -> Option<u32> {
                fold(i, at, dest, |r| read(r).into()).constant()
            }
            fn value(
                i: &Self::Instruction,
                at: &AnalysisPoint,
                dest: &Location,
                read: impl Fn(&Location) -> RegisterValue<Location>,
            ) -> RegisterValue<Location> {
                fold(i, at, dest, read)
            }
            fn literal(
                i: &Self::Instruction,
                at: &AnalysisPoint,
                facts: &ProfileSemantics<Self>,
                pool: &BTreeMap<u32, [u8; 4]>,
            ) -> Option<(Location, u32)> {
                let I::PcRelativeLoad { destination, .. } = i.inherited()? else {
                    return None;
                };
                let [
                    StaticReference {
                        target:
                            Reference::Memory {
                                address,
                                byte_len: 4,
                            },
                        kind: ReferenceKind::Read,
                        occurrence: AccessOccurrence::Always,
                    },
                ] = facts.static_references.as_slice()
                else {
                    return None;
                };
                let r = at.register_location(destination.as_register());
                Some((
                    Location::Register(r),
                    u32::from_le_bytes(*pool.get(address)?),
                ))
            }
        }
    };
}

thumb!(Arm7TdmiThumb);
thumb!(Arm946EsThumb);
