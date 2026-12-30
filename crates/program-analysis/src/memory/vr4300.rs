//! NEC VR43xx U10504EJ7V0UM00 pp. 128, 441–446 and Chapter 16.
//! Logical addresses use the sign-extended word window. Native big-endian
//! byte selection and conditional effects come from the placed profile.
use super::{Error, ImageAddress, MemoryProfile, Operand, collect};
use crate::{
    ByteSpan, RegisterAnalysis,
    profiles::vr4300::{extend, project},
};
use ::vr4300::{
    Cp0Operation, Cp0Register, GeneralRegister as R, ImplicitState, Instruction as I,
    Location as L, MemoryLocation, MemoryWidth, Reference, Vr4300Fr0, Vr4300Fr1,
};

// Consecutive 32-bit words on opposite sides of bit 31 are separated by
// a gap in the 64-bit space. Both ends must project, without wrapping.
fn span(address: u64, width: u32) -> Option<ByteSpan> {
    let first = project(address)?;
    let last = address.checked_add(u64::from(width.checked_sub(1)?))?;
    project(last)?;
    ByteSpan::new(first, width)
}

impl ImageAddress for u64 {
    fn instruction_bytes(&self, width: u32) -> Option<ByteSpan> {
        span(*self, width)
    }
}

fn operand(m: MemoryLocation, read: impl Fn(&L) -> Option<u32>) -> Result<ByteSpan, Error> {
    let base = match m.address.base {
        R::ZERO => 0,
        r => extend(read(&L::GeneralRegister(r)).ok_or(Error::Unresolved)?),
    };
    let Some(Reference::Memory { address, byte_len }) = m.resolve(base) else {
        return Err(Error::Unsupported);
    };
    let alignment = match m.width {
        MemoryWidth::Known(n) => u32::from(n),
        MemoryWidth::Merge(_) => 1,
    };
    let width = u32::from(byte_len);
    let bytes = span(address, width).ok_or(Error::Overflow)?;
    crate::alignment::check(bytes.first(), width, alignment)
}

macro_rules! implement {
    ($cpu:ty) => {
        impl MemoryProfile for $cpu {
            fn changes_mapping(ins: &I) -> bool {
                // EntryHi supplies the active ASID. TLBR replaces it too.
                // A privilege, address-mode or cacheability change also
                // invalidates the fixed storage assumptions.
                matches!(
                    ins,
                    I::MoveToCp0 {
                        destination: Cp0Register::EntryHi
                            | Cp0Register::Status
                            | Cp0Register::Config,
                        ..
                    } | I::Cp0(
                        Cp0Operation::ReadIndexedTlbEntry
                            | Cp0Operation::WriteIndexedTlbEntry
                            | Cp0Operation::WriteRandomTlbEntry
                            | Cp0Operation::ReturnFromException
                    )
                )
            }

            fn operands_with<'a>(
                a: &'a RegisterAnalysis<Self>,
                index: usize,
                read: impl Fn(&L) -> Option<u32> + Copy,
            ) -> Option<Vec<Operand<'a, L>>> {
                let item = a.graph().facts().instructions().get(index)?;
                Some(collect(
                    &item.semantics.location_accesses,
                    |access| match access.location {
                        L::Memory(m) => Some(operand(m, read).map(|bytes| (bytes, None))),
                        L::Implicit(ImplicitState::Cache(_) | ImplicitState::Tlb) => {
                            Some(Err(Error::Unsupported))
                        }
                        L::Implicit(
                            ImplicitState::Hi
                            | ImplicitState::Lo
                            | ImplicitState::LoadLinkedReservation
                            | ImplicitState::MemoryOrdering,
                        )
                        | L::GeneralRegister(_)
                        | L::Floating(_)
                        | L::Cp0(_)
                        | L::FpuControl(_)
                        | L::FpuState(_)
                        | L::Coprocessor2(_)
                        | L::Coprocessor2Control(_) => None,
                    },
                ))
            }
        }
    };
}
implement!(Vr4300Fr0);
implement!(Vr4300Fr1);

#[cfg(kani)]
mod proofs;
