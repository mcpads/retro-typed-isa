//! MC68000 integer transfers. Motorola M68000 Family Programmer's Reference
//! Manual, sections 1, 2 and 4. Only normally completing instructions count.
//! <https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf>

use crate::{RegisterAnalysis, RegisterProfile, RegisterValue};
use ::m68000::{
    AddressRegister as A, AddressRegisterLocation as Bank, AddressSize, AnalysisPoint as Point,
    Condition, ConditionCode as Flag, DataDirection, DataRegister, EffectiveAddress as Ea,
    Immediate, IndexRegister, IndexSize, Instruction as I, Location as L, Mc68000,
    OperandSize as Size, Register, RegisterPair, ShiftCount, ShiftDirection, ShiftOperation,
};
use RegisterValue::{Constant, Unknown};

fn width(size: Size) -> u8 {
    match size {
        Size::Byte => 1,
        Size::Word => 2,
        Size::Long => 4,
    }
}

fn mask(bytes: u8) -> u32 {
    u32::MAX >> (32 - 8 * bytes)
}

fn immediate(i: Immediate) -> u32 {
    match i {
        Immediate::Byte(x) => x.into(),
        Immediate::Word(x) => x.into(),
        Immediate::Long(x) => x,
    }
}

fn data(register: DataRegister, n: u8, read: impl Fn(&L) -> Option<u32>) -> Option<u32> {
    [1, 2, 4]
        .into_iter()
        .filter(|b| *b >= n)
        .find_map(|byte_len| read(&L::DataRegister { register, byte_len }))
        .map(|x| x & mask(n))
}

pub(crate) fn index_offset(
    at: Point,
    index: IndexRegister,
    read: impl Fn(&L) -> Option<u32>,
) -> Option<i32> {
    let word = index.size == IndexSize::Word;
    let n = match index.register {
        Register::Data(r) => data(r, if word { 2 } else { 4 }, read)?,
        Register::Address(r) => read(&L::AddressRegister(at.address_register(r)))?,
    };
    Some(if word { i32::from(n as i16) } else { n as i32 })
}

pub(crate) fn step(r: Bank, bytes: u8) -> i32 {
    if bytes == 1 && !matches!(r, Bank::Register(_)) {
        2
    } else {
        bytes.into()
    }
}

fn source(ea: Ea, size: Size, at: Point, read: impl Fn(&L) -> Option<u32>) -> Option<u32> {
    let n = width(size);
    Some(match ea {
        Ea::Immediate(i) => immediate(i),
        Ea::DataRegister(r) => data(r, n, read)?,
        Ea::AddressRegister(r) => read(&L::AddressRegister(at.address_register(r)))? & mask(n),
        _ => return None,
    })
}

// The operation width, rather than the requested view, determines N, Z,
// the outgoing carry and the signed overflow test.
struct ResultBits {
    value: u32,
    sign: u32,
    carry: bool,
    overflow: bool,
}

impl ResultBits {
    fn logical(size: Size, value: u32) -> Self {
        let m = mask(width(size));
        Self {
            value: value & m,
            sign: m ^ (m >> 1),
            carry: false,
            overflow: false,
        }
    }

    fn arithmetic(size: Size, left: u32, right: u32, sub: bool) -> Self {
        let mut r = Self::logical(
            size,
            if sub {
                left.wrapping_sub(right)
            } else {
                left.wrapping_add(right)
            },
        );
        r.carry = if sub { left < right } else { r.value < left };
        let differ = (left ^ right) & r.sign != 0;
        r.overflow = (differ == sub) && (left ^ r.value) & r.sign != 0;
        r
    }

    fn flag(&self, f: Flag) -> u32 {
        u32::from(match f {
            Flag::Negative => self.value & self.sign != 0,
            Flag::Zero => self.value == 0,
            Flag::Carry | Flag::Extend => self.carry,
            Flag::Overflow => self.overflow,
        })
    }
}

fn result(op: I, at: Point, read: impl Fn(&L) -> Option<u32>) -> Option<ResultBits> {
    use I::*;
    let src = |ea, size| source(ea, size, at, &read);
    let sub = matches!(
        op,
        Subtract { .. } | SubtractImmediate { .. } | SubtractQuick { .. } | CompareImmediate { .. }
    );
    Some(match op {
        MoveQuick { immediate: n, .. } => ResultBits::logical(Size::Long, n as i32 as u32),
        Move { size, source, .. } | Test { size, source } => {
            ResultBits::logical(size, src(source, size)?)
        }
        Clear { size, .. } => ResultBits::logical(size, 0),
        AddImmediate {
            size,
            immediate: n,
            destination,
        }
        | SubtractImmediate {
            size,
            immediate: n,
            destination,
        }
        | CompareImmediate {
            size,
            immediate: n,
            destination,
        } => ResultBits::arithmetic(size, src(destination, size)?, immediate(n), sub),
        AddQuick {
            size,
            immediate: n,
            destination,
        }
        | SubtractQuick {
            size,
            immediate: n,
            destination,
        } => ResultBits::arithmetic(size, src(destination, size)?, n.into(), sub),
        Add {
            size,
            data_register,
            effective_address,
            direction,
        }
        | Subtract {
            size,
            data_register,
            effective_address,
            direction,
        } => {
            let d = src(Ea::DataRegister(data_register), size)?;
            let e = src(effective_address, size)?;
            let (left, right) = if direction == DataDirection::ToDataRegister {
                (d, e)
            } else {
                (e, d)
            };
            ResultBits::arithmetic(size, left, right, sub)
        }
        Compare {
            size,
            destination,
            source,
        } => ResultBits::arithmetic(
            size,
            src(Ea::DataRegister(destination), size)?,
            src(source, size)?,
            true,
        ),
        AndImmediate {
            size,
            immediate: n,
            destination,
        } => ResultBits::logical(size, src(destination, size)? & immediate(n)),
        OrImmediate {
            size,
            immediate: n,
            destination,
        } => ResultBits::logical(size, src(destination, size)? | immediate(n)),
        ExclusiveOrImmediate {
            size,
            immediate: n,
            destination,
        } => ResultBits::logical(size, src(destination, size)? ^ immediate(n)),
        ShiftRegister {
            operation: ShiftOperation::Logical,
            size,
            direction,
            count: ShiftCount::Immediate(n @ 1..=8),
            destination,
        } => {
            let old = src(Ea::DataRegister(destination), size)?;
            let left = direction == ShiftDirection::Left;
            let mut r = ResultBits::logical(size, if left { old << n } else { old >> n });
            let bit = if left { 8 * width(size) - n } else { n - 1 };
            r.carry = old & (1 << bit) != 0;
            r
        }
        _ => return None,
    })
}

// These instructions evaluate two distinct effective addresses in order.
// A single read-modify-write destination updates its register only once.
pub(crate) fn paired(op: I) -> Option<(Ea, Ea, Size)> {
    use I::*;
    let (pair, size) = match op {
        Move {
            source,
            destination,
            size,
        } => return Some((source, destination, size)),
        CompareMemory {
            source,
            destination,
            size,
        } => {
            return Some((
                Ea::AddressPostincrement(source),
                Ea::AddressPostincrement(destination),
                size,
            ));
        }
        AddExtend { operands, size } | SubtractExtend { operands, size } => (operands, size),
        AddDecimal { operands } | SubtractDecimal { operands } => (operands, Size::Byte),
        _ => return None,
    };
    let RegisterPair::AddressPredecrement {
        source,
        destination,
    } = pair
    else {
        return None;
    };
    Some((
        Ea::AddressPredecrement(source),
        Ea::AddressPredecrement(destination),
        size,
    ))
}

pub(crate) fn auto_update(at: Point, ea: Ea, size: Size) -> Option<(Bank, i32)> {
    let (register, sign) = match ea {
        Ea::AddressPostincrement(r) => (r, 1),
        Ea::AddressPredecrement(r) => (r, -1),
        _ => return None,
    };
    let bank = at.address_register(register);
    Some((bank, sign * step(bank, width(size))))
}

fn address(op: I, at: Point, dest: Bank, get: impl Fn(&L) -> RegisterValue<L>) -> RegisterValue<L> {
    use I::*;
    let old = get(&L::AddressRegister(dest));
    let base = |r| get(&L::AddressRegister(at.address_register(r)));
    let read = |l: &L| get(l).constant();
    let update = |ea, size| {
        auto_update(at, ea, size)
            .filter(|(r, _)| *r == dest)
            .map_or(0, |(_, n)| n)
    };
    if let Some((src, dst, size)) = paired(op) {
        return old.add_signed(update(src, size) + update(dst, size));
    }
    let extend = |ea, size| match (ea, size) {
        (Ea::AddressRegister(r), AddressSize::Long) => base(r),
        (Ea::DataRegister(register), AddressSize::Long) => get(&L::DataRegister {
            register,
            byte_len: 4,
        }),
        _ => source(ea, size.into(), at, read)
            .map(|n| {
                if size == AddressSize::Word {
                    n as i16 as i32 as u32
                } else {
                    n
                }
            })
            .into(),
    };
    let delta = match op {
        MoveAddress {
            source,
            size,
            destination,
        } if at.address_register(destination) == dest => return extend(source, size),
        AddAddress {
            source,
            size,
            destination,
        }
        | SubtractAddress {
            source,
            size,
            destination,
        } if at.address_register(destination) == dest => {
            if update(source, size.into()) != 0 {
                return Unknown;
            }
            let Some(x) = extend(source, size).constant() else {
                return Unknown;
            };
            if matches!(op, AddAddress { .. }) {
                x as i32
            } else {
                x.wrapping_neg() as i32
            }
        }
        LoadEffectiveAddress { source, .. } => {
            return match source {
                Ea::AddressIndirect(r) => base(r),
                Ea::AddressDisplacement {
                    register,
                    displacement,
                } => base(register).add_signed(displacement.into()),
                Ea::AddressIndex {
                    register,
                    index,
                    displacement,
                } => index_offset(at, index, read).map_or(Unknown, |v| {
                    base(register).add_signed(v).add_signed(displacement.into())
                }),
                Ea::AbsoluteWord(n) => Constant(n as i16 as i32 as u32),
                Ea::AbsoluteLong(n) => Constant(n),
                Ea::ProgramCounterDisplacement(d) => Constant(
                    at.location
                        .logical_address()
                        .wrapping_add(2)
                        .wrapping_add_signed(d.into()),
                ),
                _ => Unknown,
            };
        }
        AddQuick {
            destination: Ea::AddressRegister(_),
            immediate,
            ..
        } => immediate.into(),
        SubtractQuick {
            destination: Ea::AddressRegister(_),
            immediate,
            ..
        } => -i32::from(immediate),
        MoveMultiple {
            size,
            registers,
            effective_address,
            ..
        } => {
            // MOVEM loads lose their old values. The postincrement base
            // receives the final address even when it is in the mask.
            let change = update(effective_address, size.into());
            if change == 0 {
                return Unknown;
            }
            change * registers.bits().count_ones() as i32
        }
        Link {
            register,
            displacement,
        } if register != A::A7 => {
            let frame = base(A::A7).add_signed(-4);
            return if dest == at.address_register(register) {
                frame
            } else if dest == at.address_register(A::A7) {
                frame.add_signed(displacement.into())
            } else {
                Unknown
            };
        }
        Unlink { register } if register != A::A7 && dest == at.address_register(A::A7) => {
            return base(register).add_signed(4);
        }
        MoveAddress { source, size, .. }
        | AddAddress { source, size, .. }
        | SubtractAddress { source, size, .. }
        | CompareAddress { source, size, .. } => update(source, size.into()),
        MoveFromStatus { destination } | ShiftMemory { destination, .. } => {
            update(destination, Size::Word)
        }
        MoveToStatus { source } | MoveToConditionCode { source } | Multiply { source, .. } => {
            update(source, Size::Word)
        }
        SetCondition { destination, .. }
        | TestAndSet { destination }
        | NegateDecimal { destination }
        | Bit { destination, .. } => update(destination, Size::Byte),
        Add {
            effective_address: ea,
            size,
            ..
        }
        | Subtract {
            effective_address: ea,
            size,
            ..
        }
        | And {
            effective_address: ea,
            size,
            ..
        }
        | Or {
            effective_address: ea,
            size,
            ..
        }
        | ExclusiveOr {
            destination: ea,
            size,
            ..
        }
        | AndImmediate {
            destination: ea,
            size,
            ..
        }
        | OrImmediate {
            destination: ea,
            size,
            ..
        }
        | ExclusiveOrImmediate {
            destination: ea,
            size,
            ..
        }
        | AddImmediate {
            destination: ea,
            size,
            ..
        }
        | SubtractImmediate {
            destination: ea,
            size,
            ..
        }
        | CompareImmediate {
            destination: ea,
            size,
            ..
        }
        | Negate {
            destination: ea,
            size,
        }
        | NegateExtend {
            destination: ea,
            size,
        }
        | Not {
            destination: ea,
            size,
        }
        | Test { source: ea, size }
        | Compare {
            source: ea, size, ..
        }
        | Clear {
            destination: ea,
            size,
        }
        | AddQuick {
            destination: ea,
            size,
            ..
        }
        | SubtractQuick {
            destination: ea,
            size,
            ..
        } => update(ea, size),
        JumpSubroutine { .. }
        | PushEffectiveAddress { .. }
        | Branch {
            kind: ::m68000::BranchKind::Subroutine,
            ..
        } => -4,
        ReturnFromSubroutine => 4,
        ReturnAndRestore => 6,
        _ => return Unknown,
    };
    old.add_signed(delta)
}

impl RegisterProfile for Mc68000 {
    const RETAIN_INSTRUCTIONS: bool = true;

    fn tracks(l: &L) -> bool {
        match l {
            L::AddressRegister(Bank::Register(A::A7) | Bank::ActiveStackPointerUnknown) => false,
            L::AddressRegister(_)
            | L::ConditionCode(_)
            | L::DataRegister {
                byte_len: 1 | 2 | 4,
                ..
            } => true,
            _ => false,
        }
    }

    fn entry_base(l: &L) -> bool {
        Self::tracks(l)
            && matches!(
                l,
                L::AddressRegister(_) | L::DataRegister { byte_len: 4, .. }
            )
    }

    fn constant(op: &I, at: &Point, l: &L, read: impl Fn(&L) -> Option<u32>) -> Option<u32> {
        match *l {
            L::AddressRegister(r) => address(*op, *at, r, |x| read(x).into()).constant(),
            L::DataRegister { .. } => Some(result(*op, *at, read)?.value),
            L::ConditionCode(f) => Some(result(*op, *at, read)?.flag(f)),
            _ => None,
        }
    }

    fn overlapping_constant(
        op: &I,
        at: &Point,
        l: &L,
        written: &L,
        read: impl Fn(&L) -> Option<u32>,
    ) -> Option<u32> {
        let (
            L::DataRegister {
                register,
                byte_len: want,
            },
            L::DataRegister { byte_len: n, .. },
        ) = (*l, *written)
        else {
            return None;
        };
        let low = result(*op, *at, &read)?.value & mask(want);
        if want <= n {
            return Some(low);
        }
        Some((data(register, want, read)? & !mask(n)) | low)
    }

    fn value(op: &I, at: &Point, l: &L, get: impl Fn(&L) -> RegisterValue<L>) -> RegisterValue<L> {
        if let L::AddressRegister(bank) = *l {
            address(*op, *at, bank, get)
        } else {
            Self::constant(op, at, l, |x| get(x).constant()).into()
        }
    }
}

// A disjunction is true as soon as either term is true, even when
// the other term has been lost at a join or was never tracked.
fn either(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    match (a, b) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}

pub(crate) fn evaluate(condition: Condition, bit: impl Fn(Flag) -> Option<bool>) -> Option<bool> {
    use Condition::*;
    use Flag::{Carry as C, Negative as N, Overflow as V, Zero as Z};
    let less = || Some(bit(N)? != bit(V)?);
    Some(match condition {
        True => true,
        False => false,
        High => !either(bit(C), bit(Z))?,
        LowOrSame => either(bit(C), bit(Z))?,
        CarryClear => !bit(C)?,
        CarrySet => bit(C)?,
        NotEqual => !bit(Z)?,
        Equal => bit(Z)?,
        OverflowClear => !bit(V)?,
        OverflowSet => bit(V)?,
        Plus => !bit(N)?,
        Minus => bit(N)?,
        GreaterOrEqual => !less()?,
        LessThan => less()?,
        GreaterThan => !either(bit(Z), less())?,
        LessOrEqual => either(bit(Z), less())?,
    })
}

impl RegisterAnalysis<Mc68000> {
    /// Evaluate a condition on the incoming CCR bits at a graph index.
    /// Returns a decision exactly when every assignment of the missing or
    /// conflicting bits agrees. Both edges remain in the graph.
    pub fn condition_before(&self, index: usize, condition: Condition) -> Option<bool> {
        self.graph().facts().instructions().get(index)?;
        evaluate(condition, |f| {
            Some(self.before(index, &L::ConditionCode(f))?.constant? != 0)
        })
    }
}
