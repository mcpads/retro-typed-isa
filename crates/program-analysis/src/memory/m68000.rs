//! M68000PRM §§2.2 and 4. Work in the logical address space, rejecting
//! individual transfers which would cross a 24-bit bus boundary.
use super::{Error, MemoryProfile, Operand};
use crate::{
    RegisterAnalysis,
    alignment::mc68000::layout,
    profiles::m68000::{auto_update, paired},
};
use ::m68000::{Instruction as I, Location as L, Mc68000, MemoryAddress as M};
use typed_isa_core::AccessKind::{Read, Write};

impl MemoryProfile for Mc68000 {
    fn operands_with<'a>(
        a: &'a RegisterAnalysis<Self>,
        index: usize,
        read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, Self::Location>>> {
        let item = a.graph().facts().instructions().get(index)?;
        let at = item.point;
        let op = *a.retained_instruction(index)?;
        let pair = paired(op);
        let prior = pair.and_then(|(src, _, size)| auto_update(at, src, size));
        // Storage facts deduplicate identical reads. CMPM, ADDX, SUBX,
        // ABCD and SBCD can read two different addresses with the same
        // register selector. MOVE always has distinct read/write facts.
        let repeated =
            pair.is_some_and(|(src, dst, _)| src == dst && !matches!(op, I::Move { .. }));
        let mut result = Vec::new();
        for source in &item.semantics.location_accesses {
            let L::Memory(mut m) = source.location else {
                continue;
            };
            if let M::StackFrame(sp) = m.address {
                m.address = match op {
                    I::ReturnFromSubroutine | I::ReturnAndRestore => M::AddressRegister(sp),
                    I::Unlink { register } => M::AddressRegister(at.address_register(register)),
                    // Exception frame shape and entry are outside this contract.
                    _ => m.address,
                };
            }
            let mut emit = |after_first: bool| {
                let spans = layout(at, m, |l| {
                    let value = read(&l)?;
                    if after_first
                        && let Some((r, offset)) = prior
                        && l == L::AddressRegister(r)
                    {
                        return Some(value.wrapping_add_signed(offset));
                    }
                    Some(value)
                });
                match spans {
                    Ok(s) if m.stride != m.element_byte_len => {
                        // MOVEP transfers two or four bytes, skipping every
                        // other address. Retain the same source for all lanes.
                        result.extend(s.indices().map(|i| Operand {
                            source,
                            bytes: s.element(i).ok_or(Error::InvalidLayout),
                        }));
                    }
                    _ => result.push(Operand {
                        source,
                        bytes: spans.map(|s| s.extent()),
                    }),
                }
            };
            emit(source.kind == Write);
            if repeated && source.kind == Read {
                emit(true);
            }
        }
        Some(result)
    }
}
