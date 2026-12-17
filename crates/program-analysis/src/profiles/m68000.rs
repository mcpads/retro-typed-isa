//! MC68000 integer transfers. Motorola M68000 Family Programmer's Reference
//! Manual, sections 1, 2 and 4. Only normally completing instructions count.
//! <https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf>

use crate::{RegisterAnalysis, RegisterProfile, RegisterValue};
use ::m68000::{
    AddressRegister as A, AddressRegisterLocation as Bank, AddressSize, AnalysisPoint as Point,
    Condition, ConditionCode as Flag, DataDirection, DataRegister, EffectiveAddress as Ea,
    Immediate, IndexRegister, IndexSize, Instruction as I, Location as L, Mc68000,
    OperandSize as Size, Register, ShiftCount, ShiftDirection, ShiftOperation,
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

fn address(op: I, at: Point, dest: Bank, get: impl Fn(&L) -> RegisterValue<L>) -> RegisterValue<L> {
    use I::*;
    let old = get(&L::AddressRegister(dest));
    let base = |r| get(&L::AddressRegister(at.address_register(r)));
    let read = |l: &L| get(l).constant();
    let update = |ea, size| match ea {
        Ea::AddressPostincrement(r) if at.address_register(r) == dest => step(dest, width(size)),
        Ea::AddressPredecrement(r) if at.address_register(r) == dest => -step(dest, width(size)),
        _ => 0,
    };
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
        Move {
            source,
            destination,
            size,
        } => update(source, size) + update(destination, size),
        MoveAddress { source, size, .. }
        | AddAddress { source, size, .. }
        | SubtractAddress { source, size, .. } => update(source, size.into()),
        MoveFromStatus { destination } => update(destination, Size::Word),
        MoveToStatus { source } | MoveToConditionCode { source } => update(source, Size::Word),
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
        _ => return Unknown,
    };
    old.add_signed(delta)
}

impl RegisterProfile for Mc68000 {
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

impl RegisterAnalysis<Mc68000> {
    /// Evaluate a condition on the incoming CCR bits at a graph index.
    /// Missing or conflicting inputs give no result. Both edges remain in the graph.
    pub fn condition_before(&self, index: usize, condition: Condition) -> Option<bool> {
        self.graph().facts().instructions().get(index)?;
        let bit = |f| Some(self.before(index, &L::ConditionCode(f))?.constant? != 0);
        use Condition::*;
        use Flag::{Carry as C, Negative as N, Overflow as V, Zero as Z};
        Some(match condition {
            True => true,
            False => false,
            High => !bit(C)? && !bit(Z)?,
            LowOrSame => bit(C)? || bit(Z)?,
            CarryClear => !bit(C)?,
            CarrySet => bit(C)?,
            NotEqual => !bit(Z)?,
            Equal => bit(Z)?,
            OverflowClear => !bit(V)?,
            OverflowSet => bit(V)?,
            Plus => !bit(N)?,
            Minus => bit(N)?,
            GreaterOrEqual => bit(N)? == bit(V)?,
            LessThan => bit(N)? != bit(V)?,
            GreaterThan => !bit(Z)? && bit(N)? == bit(V)?,
            LessOrEqual => bit(Z)? || bit(N)? != bit(V)?,
        })
    }
}
