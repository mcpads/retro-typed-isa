//! M68000PRM §§2.2 and 4. Work in the logical address space, rejecting
//! individual transfers which would cross a 24-bit bus boundary.
mod movem;
pub(crate) use movem::slots;
pub use movem::{Movem, Transfer, Update, Value, movem};

use super::{Error, ImageAddress, MemoryProfile, Operand};
use crate::{ByteSpan, RegisterAnalysis, alignment::mc68000::layout};
use ::m68000::{CodeLocation, Instruction as I, Location as L, Mc68000};

// Project only after the entire interval has been checked in both
// spaces. Code, tables and explicitly placed data use the same bus.
pub(crate) fn bus(at: CodeLocation, width: u32) -> Option<ByteSpan> {
    at.instruction_bytes(width)?;
    ByteSpan::new(at.bus_address(), width)
}

#[cfg(kani)]
mod proofs {
    use super::*;

    // A 24-bit interval fits if the first and final logical bytes
    // stay in the same 16 MiB bank. Use wider endpoints here.
    #[kani::proof]
    fn bus_interval() {
        let start: u32 = kani::any();
        let width: u32 = kani::any();
        let actual = bus(CodeLocation::new(start), width);
        let first = u64::from(start);
        let end = first + u64::from(width);
        let boundary = (first / (1 << 24) + 1) * (1 << 24);
        assert_eq!(actual.is_some(), end > first && end <= boundary);
        if let Some(span) = actual {
            let i: u32 = kani::any();
            kani::assume(i < width);
            let byte = (first + u64::from(i)) % (1 << 24);
            assert_eq!(u64::from(span.first()) + u64::from(i), byte);
            assert_eq!(
                u64::from(span.last()) + 1,
                u64::from(span.first()) + u64::from(width)
            );
        }
    }
}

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
