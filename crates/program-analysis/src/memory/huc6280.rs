//! HuC6280 logical pages under an explicit set of mapping registers.
//!
//! Hudson HuC6280 Hardware Manual §2.2, figure 2-2-1 and tables 2-2-1
//! and 2-2-2. The high three logical bits select the MPR supplying
//! A13–A20. The CPU's 21-bit bus address is separate from any device,
//! cartridge mapping or file offset.
use super::StorageWindow;
use crate::ByteSpan;
use ::huc6280::{AnalysisPoint, HuC6280, Instruction, Location, Mnemonic, SemanticError, TState};
use typed_isa_core::{AccessKind, StaticSemantics};

#[cfg(kani)]
mod proofs;

const LOW: u16 = 0x1fff;

pub(super) fn page_end(first: u16, last: u16) -> u16 {
    last.min(first | LOW)
}

pub(super) fn mapped(bank: u8, logical: u16) -> u32 {
    (u32::from(bank) << 13) | u32::from(logical & LOW)
}

/// One snapshot in MPR0 through MPR7 order. Each unknown register
/// leaves exactly one logical page unmapped. Equal banks permit aliases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageMap([Option<u8>; 8]);

/// Mapping or instruction selection failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PageError {
    /// This range does not fit in logical 16-bit space.
    #[error("logical byte range {0:?} exceeds the HuC6280 address space")]
    Range(ByteSpan),
    /// First logical byte whose mapping register is unknown.
    #[error("unknown HuC6280 mapping at {0:#06x}")]
    Unmapped(u16),
    /// The instruction does not perform the requested operation.
    #[error("expected HuC6280 {0:?}")]
    Expected(Mnemonic),
    /// The ISA has no documented rule for this selection.
    #[error(transparent)]
    Semantics(#[from] SemanticError),
}

impl PageMap {
    /// Supply the MPRs explicitly, including any unknown values.
    pub const fn new(registers: [Option<u8>; 8]) -> Self {
        Self(registers)
    }

    /// Current bank numbers in MPR0 through MPR7 order.
    pub const fn registers(self) -> [Option<u8>; 8] {
        self.0
    }

    /// Resolve a logical byte to an address on the CPU bus.
    pub fn bus(self, logical: u16) -> Result<u32, PageError> {
        let bank = self.0[usize::from(logical >> 13)].ok_or(PageError::Unmapped(logical))?;
        Ok(mapped(bank, logical))
    }

    // Clip an ordered interval to the first page it occupies.
    fn piece(self, first: u16, last: u16, space: u32) -> Result<StorageWindow, PageError> {
        let end = page_end(first, last);
        Ok(StorageWindow {
            logical: ByteSpan::new(u32::from(first), u32::from(end - first) + 1)
                .expect("nonempty page interval"),
            space,
            offset: self.bus(first)?,
        })
    }

    /// Split a nonwrapping logical span at each 8 KiB page boundary.
    /// Return the complete list in logical order or the first missing
    /// mapping. The caller assigns a storage ID to the 21-bit CPU bus.
    pub fn project(self, span: ByteSpan, space: u32) -> Result<Vec<StorageWindow>, PageError> {
        let last = u16::try_from(span.last()).map_err(|_| PageError::Range(span))?;
        let mut first = span.first();
        let mut result = Vec::new();
        while first <= span.last() {
            let window = self.piece(first as u16, last, space)?;
            first = window.logical.last() + 1;
            result.push(window);
        }
        Ok(result)
    }

    /// One full window per known page in logical order. Use the same
    /// space ID for all snapshots of this bus. Unknown pages leave gaps.
    ///
    /// For a fixed map, pass these windows to
    /// [Block::verify_mapped_memory](super::block::Block::verify_mapped_memory)
    /// and [Block::first_mapped_dependency](super::block::Block::first_mapped_dependency).
    /// They require mappings for all events including temporary saves and
    /// pulls. Account separately for aliases beyond the CPU bus.
    #[doc = concat!("\n# A block transfer after TAM\n\n```rust\n",
        include_str!("../../examples/checked_huc6280_pages.rs"), "\n```")]
    pub fn windows(self, space: u32) -> Vec<StorageWindow> {
        (0..8)
            .filter_map(|page| self.piece(page << 13, u16::MAX, space).ok())
            .collect()
    }

    /// Return the map after a TAM. A missing accumulator value forgets
    /// exactly the selected pages. TAM #0 leaves the map unchanged.
    #[must_use = "the original mapping is unchanged"]
    pub fn after_tam(mut self, op: &Instruction, a: Option<u8>) -> Result<Self, PageError> {
        if op.mnemonic() != Mnemonic::Tam {
            return Err(PageError::Expected(Mnemonic::Tam));
        }
        for index in selected(op, AccessKind::Write)? {
            self.0[index] = a;
        }
        Ok(self)
    }

    /// Read the register selected by a TMA. A valid but unknown bank
    /// gives `Ok(None)`. The ISA rejects zero and multiple selections.
    pub fn tma(self, op: &Instruction) -> Result<Option<u8>, PageError> {
        if op.mnemonic() != Mnemonic::Tma {
            return Err(PageError::Expected(Mnemonic::Tma));
        }
        let index = selected(op, AccessKind::Read)?
            .next()
            .expect("validated TMA selects one MPR");
        Ok(self.0[index])
    }
}

// Only TAM and TMA reach this projection. Their MPR accesses are
// independent of instruction location and T. Ignore the successor PC.
fn selected(op: &Instruction, kind: AccessKind) -> Result<impl Iterator<Item = usize>, PageError> {
    let facts = HuC6280::semantics(op, &AnalysisPoint::new(0, TState::Unknown))?;
    Ok(facts
        .location_accesses
        .into_iter()
        .filter_map(move |a| match a.location {
            Location::MemoryPageRegister(i) if a.kind == kind => Some(usize::from(i)),
            _ => None,
        }))
}
