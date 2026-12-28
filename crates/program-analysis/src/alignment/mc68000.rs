use super::{Access, Error};
use crate::bounds::StridedSpan;
use crate::profiles::m68000::{index_offset, step};
use m68000::{
    AddressRegisterLocation as Bank, AnalysisPoint, CodeLocation, EffectiveAddress as Ea,
    Instruction as I, Location as L, Mc68000, MemoryAddress as M, MemoryLocation,
};
use typed_isa_core::{AccessOccurrence, StaticSemantics};

/// Resolve a scalar MC68000 memory operand from the **incoming** register values.
/// Byte accesses need no alignment. Words and longwords require even addresses.
/// Returns logical addresses, retaining upper-byte aliases. Reject arithmetic
/// overflow or a span across a 24-bit bus boundary. The caller owns mapping.
///
/// Covers ordinary moves, compares, tests, and scalar arithmetic. Multi-operand
/// memory transfers, control/stack frames, strided or conditional accesses are
/// excluded. An unresolved A7 bank is never supplied to the callback.
/// See the MC68000 User's Manual, section 2, and M68000PRM, section 2.2.
pub fn verify_m68000(
    op: &I,
    at: AnalysisPoint,
    read: impl Fn(L) -> Option<u32>,
) -> Result<Vec<Access>, Error> {
    let facts = Mc68000::semantics(op, &at).map_err(|_| Error::Instruction)?;
    let direct = |e| {
        matches!(
            e,
            Ea::Immediate(_) | Ea::DataRegister(_) | Ea::AddressRegister(_)
        )
    };
    match *op {
        I::Move {
            source,
            destination,
            ..
        } if !direct(source) && !direct(destination) => return Err(Error::Unsupported),
        I::Move { .. }
        | I::MoveAddress { .. }
        | I::MoveFromStatus { .. }
        | I::MoveToStatus { .. }
        | I::MoveToConditionCode { .. }
        | I::Clear { .. }
        | I::Test { .. }
        | I::Compare { .. }
        | I::CompareImmediate { .. }
        | I::CompareAddress { .. }
        | I::Add { .. }
        | I::Subtract { .. }
        | I::AddQuick { .. }
        | I::SubtractQuick { .. }
        | I::AddImmediate { .. }
        | I::SubtractImmediate { .. }
        | I::And { .. }
        | I::Or { .. }
        | I::ExclusiveOr { .. }
        | I::AndImmediate { .. }
        | I::OrImmediate { .. }
        | I::ExclusiveOrImmediate { .. }
        | I::SetCondition { .. } => {}
        _ if facts
            .location_accesses
            .iter()
            .any(|a| matches!(a.location, L::Memory(_))) =>
        {
            return Err(Error::Unsupported);
        }
        _ => return Err(Error::NoMemory),
    }
    let mut result = Vec::new();
    for access in facts.location_accesses {
        let L::Memory(m) = access.location else {
            continue;
        };
        let n = m.element_byte_len;
        if m.element_count != 1
            || !matches!(n, 1 | 2 | 4)
            || access.occurrence != AccessOccurrence::Always
        {
            return Err(Error::Unsupported);
        }
        result.push(Access {
            kind: access.kind,
            bytes: layout(at, m, &read)?.extent(),
        });
    }
    if result.is_empty() {
        Err(Error::NoMemory)
    } else {
        Ok(result)
    }
}

// All MC68000 memory forms share the scalar base/index arithmetic.
// Apply an earlier operand's update before reading a base or narrowing a word index.
pub(crate) fn layout(
    at: AnalysisPoint,
    m: MemoryLocation,
    read: impl Fn(L) -> Option<u32>,
) -> Result<StridedSpan, Error> {
    let n = m.element_byte_len;
    if m.element_count == 0 || !matches!(n, 1 | 2 | 4 | 6) {
        return Err(Error::Unsupported);
    }
    let get = |l: &L| match l {
        L::AddressRegister(Bank::ActiveStackPointerUnknown) => None,
        L::AddressRegister(r) => {
            let v = read(*l)?;
            if let M::AfterUpdate {
                updated, change, ..
            } = m.address
                && *r == updated
            {
                Some(v.wrapping_add_signed(i32::from(change)))
            } else {
                Some(v)
            }
        }
        _ => read(*l),
    };
    let base = |r| get(&L::AddressRegister(r)).ok_or(Error::Unresolved);
    let indexed = |b: u32, i, d: i16| {
        let n = index_offset(at, i, get).ok_or(Error::Unresolved)?;
        u32::try_from(i64::from(b) + i64::from(n) + i64::from(d)).map_err(|_| Error::Overflow)
    };
    let address = match m.address {
        M::AddressRegister(r) | M::Postincrement(r) => base(r)?,
        M::Predecrement(r) => base(r)?
            .checked_add_signed(-step(r, n) * i32::from(m.element_count))
            .ok_or(Error::Overflow)?,
        M::Displacement {
            base: r,
            displacement,
        } => base(r)?
            .checked_add_signed(displacement.into())
            .ok_or(Error::Overflow)?,
        M::Indexed {
            base: r,
            index,
            displacement,
        } => indexed(base(r)?, index, displacement.into())?,
        M::AfterUpdate {
            base: r,
            index,
            displacement,
            ..
        } => match index {
            Some(i) => indexed(base(r)?, i, displacement)?,
            None => base(r)?
                .checked_add_signed(displacement.into())
                .ok_or(Error::Overflow)?,
        },
        M::ProgramCounterIndexed {
            base,
            index,
            displacement,
        } => indexed(base, index, displacement.into())?,
        M::Absolute(x) | M::ProgramCounterRelative(x) => x,
        M::StackFrame(_) => return Err(Error::Unsupported),
    };

    let span = StridedSpan::new(
        address,
        0..=u32::from(m.element_count - 1),
        m.stride.into(),
        n.into(),
        if n == 1 { 1 } else { 2 },
    )?;
    if CodeLocation::new(span.extent().last()).bus_address()
        < CodeLocation::new(address).bus_address()
    {
        return Err(Error::Overflow);
    }
    Ok(span)
}
