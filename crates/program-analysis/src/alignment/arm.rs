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
    let get = |r| match r {
        RegisterLocation::CurrentUnknown(_) => Err(Error::Unresolved),
        RegisterLocation::ProgramCounter => Err(Error::Unsupported),
        _ => read(r).ok_or(Error::Unresolved),
    };
    let (base, add, offset) = match memory.address {
        MemoryAddress::ThumbImmediateOffset { base, offset } => (base, true, u32::from(offset)),
        MemoryAddress::ThumbRegisterOffset { base, offset } => (base, true, get(offset)?),
        MemoryAddress::ArmMode2 {
            base,
            add,
            offset,
            index: IndexMode::Offset,
        } => {
            let amount = match offset {
                AddressOffsetLocation::Immediate(d) => u32::from(d),
                AddressOffsetLocation::Register {
                    register,
                    shift: ImmediateShift::LogicalLeft(bits),
                } => {
                    let scale = 1u32.checked_shl(u32::from(bits)).ok_or(Error::Overflow)?;
                    get(register)?.checked_mul(scale).ok_or(Error::Overflow)?
                }
                _ => return Err(Error::Unsupported),
            };
            (base, add, amount)
        }
        MemoryAddress::ArmMode3 {
            base,
            add,
            offset,
            index: IndexMode::Offset,
        } => {
            let amount = match offset {
                HalfwordOffsetLocation::Immediate(d) => u32::from(d),
                HalfwordOffsetLocation::Register(r) => get(r)?,
            };
            (base, add, amount)
        }
        _ => return Err(Error::Unsupported),
    };
    let start = get(base)?;
    let address = if add {
        start.checked_add(offset)
    } else {
        start.checked_sub(offset)
    }
    .ok_or(Error::Overflow)?;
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
