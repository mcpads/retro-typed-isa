//! NEC V810 U10082E §§2.1.1, 2.2.7, 3.1.4, 3.2 and 4. The memory
//! policy covers logical 32-bit memory addresses. I/O uses another bus
//! address space even when the address bits happen to coincide.
use super::{Error, MemoryProfile, Operand, Parts, collect};
use crate::{ByteSpan, RegisterAnalysis};
use ::v810::{
    AddressSpace, BitStringMemory, BitStringOperation, Instruction, Location, MemoryLocation,
    Register, V810,
};
use typed_isa_core::AccessKind;

impl MemoryProfile for V810 {
    fn operands_with<'a>(
        a: &'a RegisterAnalysis<Self>,
        index: usize,
        read: impl Fn(&Location) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, Location>>> {
        let item = a.graph().facts().instructions().get(index)?;
        let instruction = a.retained_instruction(index)?;
        let reg = |r| read(&Location::Register(r)).ok_or(Error::Unresolved);
        Some(collect(&item.semantics.location_accesses, |access| {
            match access.location {
                Location::Memory(m) => Some(scalar(m, reg)),
                Location::CacheImage(r) => reg(r).and_then(|v| cache(v, access.kind)).transpose(),
                Location::BitStringMemory(stream) => {
                    let Instruction::BitString(op) = instruction else {
                        return Some(Err(Error::Unsupported));
                    };
                    stream_words(*op, stream, reg).transpose()
                }
                // The internal instruction cache has no data-memory address.
                Location::InstructionCache
                | Location::Register(_)
                | Location::SystemRegister(_)
                | Location::Psw(_) => None,
            }
        }))
    }
}

fn scalar(
    m: MemoryLocation,
    read: impl Fn(Register) -> Result<u32, Error>,
) -> Result<Parts, Error> {
    if m.space != AddressSpace::Memory || !matches!(m.byte_len, 1 | 2 | 4) {
        return Err(Error::Unsupported);
    }
    let base = if m.base == Register::ZERO {
        0
    } else {
        read(m.base)?
    };
    let width = u32::from(m.byte_len);
    // Add the signed displacement before clearing the low address bits.
    let address = base.wrapping_add_signed(i32::from(m.displacement)) & !(width - 1);
    Ok((
        ByteSpan::new(address, width).ok_or(Error::InvalidLayout)?,
        None,
    ))
}

// Word streams are at most one turn around the address space. Each
// contiguous piece is an inclusive set of bytes. On a downward search
// through zero the low piece comes first.
fn words(first: u32, count: u32, down: bool) -> Result<Parts, Error> {
    let width = count * 4;
    let start = if down {
        first.wrapping_sub(width - 4)
    } else {
        first
    };
    if let Some(span) = ByteSpan::new(start, width) {
        return Ok((span, None));
    }
    let remaining = start.wrapping_neg();
    let high = ByteSpan::new(start, remaining).ok_or(Error::InvalidLayout)?;
    let low = ByteSpan::new(0, width - remaining).ok_or(Error::InvalidLayout)?;
    Ok(if down {
        (low, Some(high))
    } else {
        (high, Some(low))
    })
}

// CHCW, Fig. 7-2. SA selects a 256-byte boundary. Each of 128 entries
// has two data words and one tag word. Only one command can be active.
fn cache(command: u32, kind: AccessKind) -> Result<Option<Parts>, Error> {
    let transfer = match command & 0xff {
        0..=2 => return Ok(None),  // disable, clear or enable
        0x10 => AccessKind::Write, // dump
        0x20 => AccessKind::Read,  // restore
        _ => return Err(Error::Unsupported),
    };
    (kind == transfer)
        .then(|| words(command & 0xffff_ff00, 128 * 3, false))
        .transpose()
}

fn stream_words(
    op: BitStringOperation,
    stream: BitStringMemory,
    read: impl Fn(Register) -> Result<u32, Error>,
) -> Result<Option<Parts>, Error> {
    use BitStringOperation::*;
    let reg = |n| read(Register::new(n).expect("bit string register"));
    let down = match op {
        SearchOneDown | SearchZeroDown => true,
        SearchOneUp | SearchZeroUp => false,
        Or | And | Xor | Move | OrNot | AndNot | XorNot | Not => false,
    };
    let length = reg(28)?;
    if length == 0 {
        // SCH: no search. Table 5-14 TYPE6 gives arithmetic timings
        // without establishing that the bus sees no read or write.
        return match op {
            SearchOneDown | SearchZeroDown | SearchOneUp | SearchZeroUp => Ok(None),
            _ => Err(Error::Unsupported),
        };
    }
    let (address, offset) = match stream {
        BitStringMemory::Source => (30, 27),
        BitStringMemory::Destination => (29, 26),
    };
    let first = reg(address)? & !3;
    // From any start, 32k+1 bits always occupy exactly k+1 words.
    let phase = if length % 32 == 1 {
        0
    } else {
        let bit = reg(offset)? & 31;
        if down { 31 - bit } else { bit }
    };
    // A search may end early. The complete stream covers all possible
    // reads. The ISA's conditional occurrence remains on each part.
    let count = (u64::from(length) + u64::from(phase)).div_ceil(32);
    words(first, count as u32, down).map(Some)
}

#[cfg(kani)]
mod proofs;
