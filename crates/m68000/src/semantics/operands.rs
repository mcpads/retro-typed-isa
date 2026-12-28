//! M68000PRM §§2.2.3–4, ABCD, ADDX, CMPM, MOVE, SBCD, SUBX.
//! Each operand updates its base once. An indexed destination uses
//! the updated value even if only the index names the source base.
use super::*;

pub(super) enum Destination {
    Read,
    Write,
    ReadWrite,
}

pub(super) fn pair(
    source: EffectiveAddress,
    destination: EffectiveAddress,
    size: OperandSize,
    at: AnalysisPoint,
    pc: u32,
    usage: Destination,
    (accesses, references): SemanticSinks<'_>,
) {
    read_ea(source, size, at, pc, accesses, references);
    let width = size_bytes(size);
    if let Some(address) = after_update(at, source, destination, width) {
        address_inputs(destination, at, accesses);
        let location = Location::Memory(MemoryLocation::contiguous(address, width));
        match usage {
            Destination::Read => read(accesses, location),
            Destination::Write => write(accesses, location),
            Destination::ReadWrite => read_write(accesses, location),
        }
    } else {
        let access = match usage {
            Destination::Read => read_ea,
            Destination::Write => write_ea,
            Destination::ReadWrite => read_write_ea,
        };
        access(destination, size, at, pc, accesses, references);
    }
}

pub(super) fn after_update(
    at: AnalysisPoint,
    src: EffectiveAddress,
    dst: EffectiveAddress,
    width: u8,
) -> Option<MemoryAddress> {
    use EffectiveAddress::*;
    let (r, sign) = match src {
        AddressPredecrement(r) => (r, -1),
        AddressPostincrement(r) => (r, 1),
        _ => return None,
    };
    let updated = at.address_register(r);
    let (reg, index, displacement) = match dst {
        AddressIndirect(d) | AddressPostincrement(d) => (d, None, 0),
        AddressPredecrement(d) => (
            d,
            None,
            -i16::from(at.address_register(d).operand_step(width)),
        ),
        AddressDisplacement {
            register,
            displacement,
        } => (register, None, displacement),
        AddressIndex {
            register,
            index,
            displacement,
        } => (register, Some(index), i16::from(displacement)),
        _ => return None,
    };
    if reg != r && index.is_none_or(|i| i.register != Register::Address(r)) {
        return None;
    }
    Some(MemoryAddress::AfterUpdate {
        updated,
        change: sign * (updated.operand_step(width) as i8),
        base: at.address_register(reg),
        index,
        displacement,
    })
}

// A common unknown base translates two byte sets by the same amount
// on the 24-bit bus. No register value or distinct-base alias is assumed.
pub(super) fn relative(memory: MemoryLocation) -> Option<(AddressRegisterLocation, u32)> {
    use MemoryAddress::*;
    if memory.element_count == 0 || memory.element_byte_len == 0 {
        return None;
    }
    match memory.address {
        AddressRegister(r) | Postincrement(r) => Some((r, 0)),
        Predecrement(r) | StackFrame(r) => {
            let step = u32::from(r.operand_step(memory.element_byte_len));
            Some((r, 0u32.wrapping_sub(step * u32::from(memory.element_count))))
        }
        Displacement { base, displacement } => Some((base, displacement as u32)),
        AfterUpdate {
            updated,
            change,
            base,
            index: None,
            displacement,
        } if updated == base => Some((base, (i32::from(change) + i32::from(displacement)) as u32)),
        _ => None,
    }
}
