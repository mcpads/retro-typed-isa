//! Zilog UM008011-0816, load, exchange, call and return groups.
//! Port cycles and repeated block operations need separate contracts.
use super::{Error, MemoryProfile, Operand, Parts, byte, collect};
use crate::{ByteSpan, RegisterAnalysis};
use z80::{Instruction as I, Location as L, MemoryAddress as M, Register16 as Pair, Z80};

impl MemoryProfile for Z80 {
    fn operands_with<'a>(
        a: &'a RegisterAnalysis<Self>,
        index: usize,
        read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, Self::Location>>> {
        let item = a.graph().facts().instructions().get(index)?;
        let op = a.retained_instruction(index)?;
        Some(collect(
            &item.semantics.location_accesses,
            |source| match source.location {
                L::Port(_) => Some(Err(Error::Unsupported)),
                L::Memory { address, byte_len } => Some(resolve(read, op, address, byte_len)),
                _ => None,
            },
        ))
    }
}

fn resolve(
    read: impl Fn(&L) -> Option<u32> + Copy,
    op: &I,
    address: M,
    width: u8,
) -> Result<Parts, Error> {
    use I::*;
    // A single observation of a loop body cannot bound the whole transfer.
    if matches!(op, Ldir | Lddr | Cpir | Cpdr | Inir | Indr | Otir | Otdr) {
        return Err(Error::Unsupported);
    }
    let pair = |r| crate::profiles::z80::pair(r, read).ok_or(Error::Unresolved);
    let start = match address {
        M::Absolute(n) => n,
        M::Bc => pair(Pair::Bc)?,
        M::De => pair(Pair::De)?,
        M::Hl => pair(Pair::Hl)?,
        M::Sp => {
            let sp = pair(Pair::Sp)?;
            match op {
                Push(_) | PushIx(_) | Call(_) | CallCond(..) | Rst(_) => sp.wrapping_sub(2),
                Pop(_) | PopIx(_) | Ret | RetCond(_) | Reti | Retn | ExSPHL | ExSpIx(_) => sp,
                _ => return Err(Error::Unsupported),
            }
        }
        M::IndexDisplacement {
            index: r,
            displacement,
        } => crate::profiles::z80::index_value(r, read)
            .ok_or(Error::Unresolved)?
            .wrapping_add_signed(i16::from(displacement)),
    };
    match (start, width) {
        (u16::MAX, 2) => Ok((byte(0xffff), Some(byte(0)))),
        (_, 1 | 2) => Ok((
            ByteSpan::new(start.into(), width.into()).expect("Z80 byte or word"),
            None,
        )),
        _ => Err(Error::Unsupported),
    }
}
