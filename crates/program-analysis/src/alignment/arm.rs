use super::{Access, Error, check};
use arm7tdmi::{
    AddressOffsetLocation, AnalysisPoint, HalfwordOffsetLocation, ImmediateShift, IndexMode,
    Location, MemoryAddress, MemoryWidth, RegisterLocation,
};
use typed_isa_core::{AccessOccurrence, StaticSemantics};

/// Check one unconditional register-relative scalar access in ARM or Thumb
/// state. Use the exact profile and pre-instruction register values. Supply
/// a layout alignment in bytes. This field check also requires natural
/// alignment so the computed address is the first byte of the transfer.
/// It rejects rotated word loads even when they are legal instructions.
///
/// Accepts immediate, register and LSL-scaled offsets without write-back.
/// Address formation must preserve every bit and stay in one 32-bit byte
/// space. For PC-relative literals use the profile's static references.
/// See ARM DDI 0100I, A5 (addressing modes 2 and 3) and the Thumb load
/// and store formats in ARM DDI 0210C.
pub fn verify_arm_offset<P>(
    op: &P::Instruction,
    at: AnalysisPoint,
    alignment: u32,
    read: impl Fn(RegisterLocation) -> Option<u32>,
) -> Result<Access, Error>
where
    P: StaticSemantics<CodeLocation = u32, AnalysisPoint = AnalysisPoint, Location = Location>,
{
    P::encode_one(op, &at.location).map_err(|_| Error::Instruction)?;
    let facts = P::semantics(op, &at).map_err(|_| Error::Instruction)?;
    let mut operands = facts.location_accesses.iter().filter_map(|a| {
        if let Location::Memory(memory) = a.location {
            Some((a, memory))
        } else {
            None
        }
    });
    let (access, memory) = operands.next().ok_or(Error::NoMemory)?;
    if access.occurrence != AccessOccurrence::Always || operands.next().is_some() {
        return Err(Error::Unsupported);
    }
    let MemoryWidth::Known(width @ (1 | 2 | 4)) = memory.width else {
        return Err(Error::Unsupported);
    };
    let address = scalar_address(memory.address, Rule::Field, read)?;
    let width = u32::from(width);
    let bytes = check(address, width, alignment)?;
    if !address.is_multiple_of(width) {
        return Err(Error::Misaligned {
            address,
            alignment: width,
        });
    }
    Ok(Access {
        kind: access.kind,
        bytes,
    })
}

pub(crate) enum Rule {
    // The existing layout contract admits offset addressing with LSL only.
    Field,
    // Address of the particular transfer, independent of base write-back.
    Transfer(AnalysisPoint),
    // The base update includes the offset even for post-indexing.
    WriteBack,
}

pub(crate) fn input(
    r: RegisterLocation,
    read: impl Fn(RegisterLocation) -> Option<u32>,
) -> Result<u32, Error> {
    match r {
        RegisterLocation::CurrentUnknown(_) => Err(Error::Unresolved),
        RegisterLocation::ProgramCounter => Err(Error::Unsupported),
        _ => read(r).ok_or(Error::Unresolved),
    }
}

pub(crate) fn scalar_address(
    address: MemoryAddress,
    rule: Rule,
    read: impl Fn(RegisterLocation) -> Option<u32>,
) -> Result<u32, Error> {
    scalar_address_with_carry(address, rule, read, || None)
}

pub(crate) fn scalar_address_with_carry(
    address: MemoryAddress,
    rule: Rule,
    read: impl Fn(RegisterLocation) -> Option<u32>,
    carry: impl FnOnce() -> Option<bool>,
) -> Result<u32, Error> {
    use ImmediateShift::LogicalLeft;
    let get = |r| input(r, &read);
    let get_base = |r| match (&rule, r) {
        (Rule::Transfer(at), RegisterLocation::ProgramCounter) => {
            at.location.checked_add(8).ok_or(Error::Overflow)
        }
        _ => get(r),
    };
    if let MemoryAddress::ArmMode2 { base, index, .. }
    | MemoryAddress::ArmMode3 { base, index, .. } = address
    {
        match (&rule, index) {
            (_, IndexMode::CoprocessorUnindexed) => return Err(Error::Unsupported),
            (_, IndexMode::Offset)
            | (Rule::Transfer(_), IndexMode::PreIndexed)
            | (Rule::WriteBack, _) => {}
            (Rule::Field, _) => return Err(Error::Unsupported),
            (Rule::Transfer(_), IndexMode::PostIndexed | IndexMode::PostIndexedUser) => {
                return get_base(base);
            }
        }
    }
    let (base, add, offset) = match address {
        MemoryAddress::ThumbImmediateOffset { base, offset } => (base, true, u32::from(offset)),
        MemoryAddress::ThumbRegisterOffset { base, offset } => (base, true, get(offset)?),
        MemoryAddress::ArmMode2 {
            base, add, offset, ..
        } => {
            let amount = match offset {
                AddressOffsetLocation::Immediate(d) => u32::from(d),
                AddressOffsetLocation::Register {
                    register,
                    shift: LogicalLeft(bits),
                } => {
                    let scale = 1u32.checked_shl(u32::from(bits)).ok_or(Error::Overflow)?;
                    get(register)?.checked_mul(scale).ok_or(Error::Overflow)?
                }
                AddressOffsetLocation::Register { .. } if matches!(rule, Rule::Field) => {
                    return Err(Error::Unsupported);
                }
                AddressOffsetLocation::Register {
                    register,
                    shift: ImmediateShift::RotateRightExtended,
                } => crate::profiles::arm::rrx(get(register)?, carry().ok_or(Error::Unresolved)?),
                AddressOffsetLocation::Register { register, shift } => {
                    let value = crate::RegisterValue::Constant(get(register)?);
                    crate::profiles::arm::immediate_shift(value, shift)
                        .constant()
                        .ok_or(Error::Unresolved)?
                }
            };
            (base, add, amount)
        }
        MemoryAddress::ArmMode3 {
            base, add, offset, ..
        } => {
            let amount = match offset {
                HalfwordOffsetLocation::Immediate(d) => u32::from(d),
                HalfwordOffsetLocation::Register(r) => get(r)?,
            };
            (base, add, amount)
        }
        _ => return Err(Error::Unsupported),
    };
    let start = get_base(base)?;
    if add {
        start.checked_add(offset)
    } else {
        start.checked_sub(offset)
    }
    .ok_or(Error::Overflow)
}
