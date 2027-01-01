//! ARM DDI 0029E, ARM and Thumb instruction sets, and ARM DDI 0100I,
//! sections A4 and A5 (data processing and PC-relative word loads).
//! ARMv5TE doubleword transfers also use the mode 3 write-back rule.
use crate::{RegisterProfile, RegisterValue};
use RegisterValue::{Constant, Unknown};
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiArm, Arm7TdmiThumb, ArmInstruction as A, Condition, DataOperation,
    ImmediateShift, IndexMode, Location, LowRegister, Operand2, Reference, Register, RegisterBank,
    RegisterLocation, ShiftKind, ThumbAddOperand, ThumbHighOperation, ThumbImmediateOperation,
    ThumbInstruction as I, TransferWidth,
};
#[cfg(feature = "arm946e-s")]
use arm946e_s::{Arm946EsArm, Arm946EsThumb, ArmInstruction as ArmV5, ThumbInstruction as V5};
use std::collections::BTreeMap;
use typed_isa_core::{
    AccessOccurrence, LocationAccess, ProfileSemantics, ReferenceKind, StaticReference,
};

mod product;
pub(crate) use product::product;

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

trait Inherited<Base> {
    fn inherited(&self) -> Option<&Base>;
}

impl<T> Inherited<T> for T {
    fn inherited(&self) -> Option<&Self> {
        Some(self)
    }
}

#[cfg(feature = "arm946e-s")]
impl Inherited<A> for ArmV5 {
    fn inherited(&self) -> Option<&A> {
        if let Self::Armv4T(i) = self {
            Some(i)
        } else {
            None
        }
    }
}

#[cfg(feature = "arm946e-s")]
impl Inherited<I> for V5 {
    fn inherited(&self) -> Option<&I> {
        if let Self::Armv4T(i) = self {
            Some(i)
        } else {
            None
        }
    }
}

// A2.8 and A4.1.23. A normally completed pre-v6 word LDR reads the
// aligned word and rotates it by the low bits of the effective address.
fn arm_load(i: &impl Inherited<A>, pc: u32) -> Option<(Register, u32)> {
    let op = i.inherited()?;
    match *op {
        A::SingleTransfer {
            condition: Condition::Always,
            load: true,
            width: TransferWidth::Word,
            register,
            address,
        } if address.base == Register::PC
            && address.index == IndexMode::Offset
            && register != Register::PC =>
        {
            Some((register, 8 * (op.pc_relative_address(pc)? & 3)))
        }
        _ => None,
    }
}

fn thumb_load(i: &impl Inherited<I>, _pc: u32) -> Option<(Register, u32)> {
    match *i.inherited()? {
        I::PcRelativeLoad { destination, .. } => Some((destination.as_register(), 0)),
        _ => None,
    }
}

// ARM DDI 0100I §A5.1. The decoder already expands the immediate
// zero encodings. A register-specified shift uses Rs[7:0] literally.
pub(crate) fn shift(
    value: RegisterValue<Location>,
    kind: ShiftKind,
    amount: u8,
) -> RegisterValue<Location> {
    use ShiftKind::*;
    match (kind, amount) {
        (_, 0) => value,
        (LogicalLeft | LogicalRight, 32..) => Constant(0),
        (LogicalLeft, _) => value.left(amount),
        (LogicalRight, _) => value.right(amount),
        (ArithmeticRight, _) => value.arithmetic_right(amount),
        (RotateRight, _) => value.rotate_right(amount),
    }
}

pub(crate) fn immediate_shift(
    value: RegisterValue<Location>,
    op: ImmediateShift,
) -> RegisterValue<Location> {
    use ImmediateShift::*;
    match op {
        LogicalLeft(n) => shift(value, ShiftKind::LogicalLeft, n),
        LogicalRight(n) => shift(value, ShiftKind::LogicalRight, n),
        ArithmeticRight(n) => shift(value, ShiftKind::ArithmeticRight, n),
        RotateRight(n) => shift(value, ShiftKind::RotateRight, n),
        RotateRightExtended => Unknown,
    }
}

// A5.1 and A5.2. Only use RRX when the incoming carry is established.
pub(crate) fn rrx(value: u32, carry: bool) -> u32 {
    (u32::from(carry) << 31) | (value >> 1)
}

pub(crate) fn shifted_operand(
    second: Operand2,
    reg: impl Fn(Register) -> RegisterValue<Location>,
) -> RegisterValue<Location> {
    match second {
        Operand2::Immediate(n) => Constant(n.resolved_value()),
        Operand2::Register { register, shift } => immediate_shift(reg(register), shift),
        Operand2::RegisterShift {
            register,
            kind,
            amount,
        } => {
            let Some(n) = reg(amount).constant() else {
                return Unknown;
            };
            shift(reg(register), kind, n as u8)
        }
    }
}

fn arm_mask(
    i: &impl Inherited<A>,
    at: &AnalysisPoint,
    read: impl Fn(&Location) -> Option<u32>,
) -> Option<u32> {
    let A::DataProcessing {
        operation: DataOperation::And,
        first,
        second,
        ..
    } = *i.inherited()?
    else {
        return None;
    };
    let reg = |r| {
        if r == Register::PC {
            None
        } else {
            read(&Location::Register(at.register_location(r)))
        }
    };
    reg(first).or_else(|| shifted_operand(second, |r| reg(r).into()).constant())
}

fn thumb_mask(
    i: &impl Inherited<I>,
    at: &AnalysisPoint,
    read: impl Fn(&Location) -> Option<u32>,
) -> Option<u32> {
    let I::Alu {
        operation: arm7tdmi::ThumbAluOperation::And,
        destination,
        source,
    } = *i.inherited()?
    else {
        return None;
    };
    let reg = |r: LowRegister| read(&Location::Register(at.register_location(r.as_register())));
    reg(destination).or_else(|| reg(source))
}

fn fold_arm(
    i: &impl Inherited<A>,
    at: &AnalysisPoint,
    dest: &Location,
    read: impl Fn(&Location) -> RegisterValue<Location>,
) -> RegisterValue<Location> {
    let Some(&A::DataProcessing {
        condition: Condition::Always,
        operation,
        destination,
        first,
        second,
        ..
    }) = i.inherited()
    else {
        return Unknown;
    };
    let location = |r| Location::Register(at.register_location(r));
    if destination == Register::PC || *dest != location(destination) {
        return Unknown;
    }
    // A program counter operand has instruction-specific rules. Leave it
    // unknown. Only the profile can supply a resolved literal address.
    let reg = |r| {
        if r == Register::PC {
            Unknown
        } else {
            read(&location(r))
        }
    };
    let rhs = shifted_operand(second, reg);
    match operation {
        DataOperation::Move => rhs,
        DataOperation::And => reg(first).and(rhs),
        DataOperation::Add => reg(first).plus(rhs),
        DataOperation::Subtract => rhs
            .constant()
            .map_or(Unknown, |n| reg(first).add_signed(n.wrapping_neg() as i32)),
        DataOperation::Or => reg(first)
            .constant()
            .zip(rhs.constant())
            .map(|(x, y)| x | y)
            .into(),
        _ => Unknown,
    }
}

// Apply an update only to the physical base on the executing path. An
// offset load to Rn or an LDM without write-back may overwrite that
// register with unknown memory contents.
pub(crate) fn block_delta(i: &A, at: &AnalysisPoint, dest: &Location) -> Option<i32> {
    use arm7tdmi::BlockAddressing::*;
    let A::BlockTransfer {
        addressing,
        base,
        write_back: true,
        registers,
        ..
    } = *i
    else {
        return None;
    };
    let size = 4 * registers.bits().count_ones() as i32;
    (*dest == Location::Register(at.register_location(base))).then_some(match addressing {
        IncrementAfter | IncrementBefore => size,
        DecrementAfter | DecrementBefore => -size,
    })
}

pub(crate) fn indexed_write_back(
    accesses: &[LocationAccess<Location>],
    dest: &Location,
    carry: Option<bool>,
    read: impl Fn(&Location) -> Option<u32>,
) -> Option<u32> {
    use crate::alignment::arm::{Rule, scalar_address_with_carry};
    use arm7tdmi::MemoryAddress::{ArmMode2, ArmMode3};
    accesses.iter().find_map(|a| {
        let Location::Memory(m) = a.location else {
            return None;
        };
        let (ArmMode2 { base, index, .. } | ArmMode3 { base, index, .. }) = m.address else {
            return None;
        };
        if index == IndexMode::Offset || *dest != Location::Register(base) {
            return None;
        }
        scalar_address_with_carry(
            m.address,
            Rule::WriteBack,
            |r| read(&Location::Register(r)),
            || carry,
        )
        .ok()
    })
}

// Conditional writes keep both possible origins and lose their constant
// in the common transfer rule.
fn fold_arm7(
    i: &A,
    at: &AnalysisPoint,
    dest: &Location,
    read: impl Fn(&Location) -> RegisterValue<Location>,
) -> RegisterValue<Location> {
    use arm7tdmi::{AddressingMode2, AddressingMode3};
    let base = match *i {
        A::Multiply {
            condition: Condition::Always,
            ..
        }
        | A::MultiplyLong {
            condition: Condition::Always,
            ..
        } => {
            return product(i, |r| {
                read(&Location::Register(at.register_location(r))).constant()
            })
            .and_then(|p| p.word(at, dest))
            .into();
        }
        A::BlockTransfer {
            condition: Condition::Always,
            ..
        } => {
            return block_delta(i, at, dest).map_or(Unknown, |delta| read(dest).add_signed(delta));
        }
        A::SingleTransfer {
            condition: Condition::Always,
            address: AddressingMode2 { base, index, .. },
            ..
        }
        | A::HalfwordTransfer {
            condition: Condition::Always,
            address: AddressingMode3 { base, index, .. },
            ..
        } if index != IndexMode::Offset => base,
        _ => return fold_arm(i, at, dest, read),
    };
    indexed_base::<Arm7TdmiArm>(i, at, base, dest, read)
}

#[cfg(feature = "arm946e-s")]
fn fold_arm946(
    i: &ArmV5,
    at: &AnalysisPoint,
    dest: &Location,
    read: impl Fn(&Location) -> RegisterValue<Location>,
) -> RegisterValue<Location> {
    match *i {
        ArmV5::Armv4T(ref shared) => fold_arm7(shared, at, dest, read),
        ArmV5::DoublewordTransfer {
            condition: Condition::Always,
            address,
            ..
        } if address.index != IndexMode::Offset => {
            indexed_base::<Arm946EsArm>(i, at, address.base, dest, read)
        }
        _ => Unknown,
    }
}

fn indexed_base<
    S: typed_isa_core::StaticSemantics<AnalysisPoint = AnalysisPoint, Location = Location>,
>(
    i: &S::Instruction,
    at: &AnalysisPoint,
    base: Register,
    dest: &Location,
    read: impl Fn(&Location) -> RegisterValue<Location>,
) -> RegisterValue<Location> {
    if *dest != Location::Register(at.register_location(base)) {
        return Unknown;
    }
    // Reuse the profile's physical index register and the checked offset
    // calculation. No access to the previous or new base is implied.
    let Ok(facts) = S::semantics(i, at) else {
        return Unknown;
    };
    indexed_write_back(&facts.location_accesses, dest, None, |r| read(r).constant()).into()
}

fn fold_thumb(
    i: &impl Inherited<I>,
    at: &AnalysisPoint,
    dest: &Location,
    read: impl Fn(&Location) -> RegisterValue<Location>,
) -> RegisterValue<Location> {
    use I::*;
    let Some(i) = i.inherited() else {
        return Unknown;
    };
    if let I::MultipleTransfer {
        load,
        base,
        registers,
    } = *i
    {
        if *dest != Location::Register(at.register_location(base.as_register()))
            || (load && registers.bits() & (1 << base.as_register().index()) != 0)
        {
            return Unknown;
        }
        return read(dest).add_signed(4 * registers.bits().count_ones() as i32);
    }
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
        } => shift(low(source), kind, amount),
        Alu {
            operation,
            destination,
            source,
        } => {
            use arm7tdmi::ThumbAluOperation as Op;
            if operation == Op::Multiply {
                return low(destination)
                    .constant()
                    .zip(low(source).constant())
                    .map(|(a, b)| a.wrapping_mul(b))
                    .into();
            }
            if operation == Op::And {
                return low(destination).and(low(source));
            }
            let kind = match operation {
                Op::LogicalShiftLeft => ShiftKind::LogicalLeft,
                Op::LogicalShiftRight => ShiftKind::LogicalRight,
                Op::ArithmeticShiftRight => ShiftKind::ArithmeticRight,
                Op::RotateRight => ShiftKind::RotateRight,
                _ => return Unknown,
            };
            let Some(n) = low(source).constant() else {
                return Unknown;
            };
            shift(low(destination), kind, n as u8)
        }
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

macro_rules! arm_profile {
    ($cpu:ty, $fold:ident, $load:ident, $mask:ident) => {
        impl RegisterProfile for $cpu {
            inline_encoding!();

            const RETAIN_INSTRUCTIONS: bool = true;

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
                $fold(i, at, dest, |r| read(r).into()).constant()
            }
            fn result_mask(
                i: &Self::Instruction,
                at: &AnalysisPoint,
                _: &Location,
                read: impl Fn(&Location) -> Option<u32>,
            ) -> Option<u32> {
                $mask(i, at, read)
            }
            fn value(
                i: &Self::Instruction,
                at: &AnalysisPoint,
                dest: &Location,
                read: impl Fn(&Location) -> RegisterValue<Location>,
            ) -> RegisterValue<Location> {
                $fold(i, at, dest, read)
            }
            fn literal(
                i: &Self::Instruction,
                at: &AnalysisPoint,
                facts: &ProfileSemantics<Self>,
                pool: &BTreeMap<u32, [u8; 4]>,
            ) -> Option<(Location, u32)> {
                let (destination, rotation) = $load(i, at.location)?;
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
                let r = at.register_location(destination);
                Some((
                    Location::Register(r),
                    u32::from_le_bytes(*pool.get(address)?).rotate_right(rotation),
                ))
            }
        }
    };
}

arm_profile!(Arm7TdmiArm, fold_arm7, arm_load, arm_mask);
#[cfg(feature = "arm946e-s")]
arm_profile!(Arm946EsArm, fold_arm946, arm_load, arm_mask);
arm_profile!(Arm7TdmiThumb, fold_thumb, thumb_load, thumb_mask);
#[cfg(feature = "arm946e-s")]
arm_profile!(Arm946EsThumb, fold_thumb, thumb_load, thumb_mask);
