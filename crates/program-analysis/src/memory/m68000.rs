//! M68000PRM §§2.2 and 4. Work in the logical address space, rejecting
//! individual transfers which would cross a 24-bit bus boundary.
mod movem;
pub(crate) use movem::slots;
pub use movem::{Movem, Transfer, Update, Value, movem};

use super::{Error, MemoryProfile, Operand};
use crate::{RegisterAnalysis, alignment::mc68000::layout};
use ::m68000::{Instruction as I, Location as L, Mc68000};

impl MemoryProfile for Mc68000 {
    fn operands_with<'a>(
        a: &'a RegisterAnalysis<Self>,
        index: usize,
        read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, Self::Location>>> {
        let item = a.graph().facts().instructions().get(index)?;
        let at = item.point;
        let op = *a.retained_instruction(index)?;
        let mut result = Vec::new();
        for source in &item.semantics.location_accesses {
            let L::Memory(m) = source.location else {
                continue;
            };
            // RTE can consume a frame whose shape is outside this contract.
            let spans = if matches!(op, I::ReturnFromException) {
                Err(Error::Unsupported)
            } else {
                layout(at, m, |l| read(&l))
            };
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
        }
        Some(result)
    }
}
