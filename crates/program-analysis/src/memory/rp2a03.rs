//! MOS MCS6500 Programming Manual, indexed addressing and stack.
//! See the [addressing modes](https://www.masswerk.at/6502/6502_instruction_set.html).
use super::{Error, MemoryProfile, Operand, Parts, byte, collect};
use crate::{ByteSpan, RegisterAnalysis};
use rp2a03::{
    AddressingMode::*,
    Location::{self, Memory, Register},
    MemoryAddress::{self, *},
    Mnemonic::{self, Ahx, Shx, Shy, Tas},
    Operand as Arg,
    RegisterLocation::{self, StackPointer, X, Y},
    Rp2A03,
};
use typed_isa_core::AccessKind;

impl MemoryProfile for Rp2A03 {
    fn operands(a: &RegisterAnalysis<Self>, index: usize) -> Option<Vec<Operand<'_, Location>>> {
        let item = a.graph.facts().instructions().get(index)?;
        let op = a.retained_instruction(index)?.mnemonic();
        let read = |r| u8::try_from(a.before(index, &Register(r))?.constant?).ok();
        let mut stack_offset = 0;
        Some(collect(&item.semantics.location_accesses, |access| {
            let Memory(m) = access.location else {
                return None;
            };
            let result = resolve(m, op, access.kind, stack_offset, read);
            if m == Stack {
                stack_offset += 1;
            }
            Some(result)
        }))
    }
}

fn resolve(
    memory: MemoryAddress,
    op: Mnemonic,
    kind: AccessKind,
    stack_offset: u8,
    read: impl Fn(RegisterLocation) -> Option<u8>,
) -> Result<Parts, Error> {
    let address = match memory {
        Direct(addr) => addr,
        // The high byte of these unofficial stores may change.
        Effective { .. } if matches!(op, Ahx | Shx | Shy | Tas) => return Err(Error::Unsupported),
        Effective { mode, operand } => {
            let reg = match mode {
                ZeroPageX | AbsoluteX => X,
                ZeroPageY | AbsoluteY => Y,
                _ => return Err(Error::Unresolved),
            };
            let n = read(reg).ok_or(Error::Unresolved)?;
            match operand {
                Arg::Byte(b) => u16::from(b.wrapping_add(n)),
                Arg::Word(w) => w.wrapping_add(u16::from(n)),
                _ => return Err(Error::Unsupported),
            }
        }
        Pointer { .. } | InterruptVector => {
            let [lo, hi] = memory
                .pointer_bytes(read(X))
                .ok_or(Error::Unresolved)?
                .map(u32::from);
            return Ok(if hi == lo + 1 {
                (ByteSpan::new(lo, 2).expect("16-bit pointer"), None)
            } else {
                (byte(lo), Some(byte(hi)))
            });
        }
        Stack => {
            let s = read(StackPointer).ok_or(Error::Unresolved)?;
            let offset = match kind {
                AccessKind::Write => s.wrapping_sub(stack_offset),
                AccessKind::Read => s.wrapping_add(stack_offset + 1),
            };
            0x100 | u16::from(offset)
        }
    };
    Ok((byte(u32::from(address)), None))
}
