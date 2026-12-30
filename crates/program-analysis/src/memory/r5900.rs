//! EE Core v6.0, main-memory transfers. All addresses here are virtual.
//! The CPU profile selects bytes after adding the signed displacement.
use super::{Error, MemoryProfile, Operand, collect};
use crate::{ByteSpan, RegisterAnalysis, alignment, profiles::r5900::low};
use ::r5900::{
    GeneralRegister, ImplicitState, Instruction, InstructionForm as F, Location as L,
    MemoryLocation, MemoryWidth, Operands, R5900, Reference, SystemControlRegister as C,
    VectorControlRegister, VectorState,
};
use typed_isa_core::AccessKind;

impl MemoryProfile for R5900 {
    fn changes_mapping(i: &Instruction) -> bool {
        // EE Core User's Manual §§3.2, 5. TLBR replaces EntryHi (ASID).
        // Status and ERET can change the active address space via ERL.
        matches!(i.form(), F::Tlbwi | F::Tlbwr | F::Tlbr | F::Eret)
            || matches!(
                (i.form(), i.operands()),
                (
                    F::Mtc0,
                    Operands::SystemControl {
                        control: C::EntryHigh | C::Status,
                        ..
                    }
                )
            )
    }

    fn operands_with<'a>(
        analysis: &'a RegisterAnalysis<Self>,
        index: usize,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, L>>> {
        let item = analysis.graph().facts().instructions().get(index)?;
        Some(collect(&item.semantics.location_accesses, |a| {
            match a.location {
                L::Memory(m) => Some(span(m, read).map(|bytes| (bytes, None))),
                L::VectorMemory(_)
                | L::Implicit(ImplicitState::Cache(_))
                | L::VectorState(VectorState::MicroExecution) => Some(Err(Error::Unsupported)),
                // A write to CMSAR1 can start a VU1 microprogram (VU §5.1.3).
                L::VectorControl(VectorControlRegister::CALL_ADDRESS_ONE)
                    if a.kind == AccessKind::Write =>
                {
                    Some(Err(Error::Unsupported))
                }
                _ => None,
            }
        }))
    }
}

fn span(m: MemoryLocation, read: impl Fn(&L) -> Option<u32>) -> Result<ByteSpan, Error> {
    let base = if m.address.base == GeneralRegister::ZERO {
        0
    } else {
        read(&low(m.address.base)).ok_or(Error::Unresolved)?
    };
    let Some(Reference::Memory { address, byte_len }) = m.resolve(base) else {
        return Err(Error::Unsupported);
    };
    // EE LQ/SQ already select an aligned block. LQC2/SQC2 preserve EA
    // and require natural alignment. Merges select only the transferred
    // part of the containing word or doubleword.
    let alignment = match m.width {
        MemoryWidth::Known(n) => u32::from(n),
        MemoryWidth::Merge(_) => 1,
    };
    alignment::check(address, u32::from(byte_len), alignment)
}

#[cfg(kani)]
mod proofs;
