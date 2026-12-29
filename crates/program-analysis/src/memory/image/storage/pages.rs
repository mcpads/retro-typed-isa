//! The entry map declares where code and protected data live. A TAM
//! affects subsequent fetches and operands, never those declarations.
use super::{
    ByteSpan, ImageError, MappedImage, Piece, Policy, PreparedImage, RegisterAnalysis,
    StorageError, StorageTarget, Violation,
};
use crate::{
    alignment::Access,
    memory::{
        Reason,
        huc6280::{PageMap, mapped, page_end},
    },
};
use ::huc6280::{
    AnalysisPoint, HuC6280,
    Location::{MemoryPageRegister as Mpr, Register},
    RegisterLocation::{self, Accumulator, StackPointer, X, Y},
    SemanticError,
};
use typed_isa_core::{AccessKind, AccessOccurrence};

/// A possible data access at a reachable HuC6280 instruction. Pieces
/// stop at both logical operand boundaries and page boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageAccess {
    /// Index in the logical operand list for this case.
    pub operand: usize,
    /// Inclusive 16-bit logical bytes.
    pub logical: ByteSpan,
    /// Corresponding inclusive 21-bit CPU bus bytes.
    pub bus: ByteSpan,
    /// Required permission.
    pub kind: AccessKind,
    /// Occurrence from the original instruction.
    pub occurrence: AccessOccurrence,
}

impl PageAccess {
    fn new(
        operand: usize,
        logical: ByteSpan,
        bank: u8,
        kind: AccessKind,
        occurrence: AccessOccurrence,
    ) -> Self {
        let start = mapped(bank, logical.first() as u16);
        let bus = ByteSpan::new(start, logical.last() - logical.first() + 1)
            .expect("single page on the 21-bit bus");
        Self {
            operand,
            logical,
            bus,
            kind,
            occurrence,
        }
    }
}

/// All reachable fetches have their declared identities. Every data
/// alternative passed both permission checks.
#[derive(Debug)]
pub struct PagedAnalysis {
    ordinary: RegisterAnalysis<HuC6280>,
    accesses: Vec<Vec<PageAccess>>,
}

impl PagedAnalysis {
    /// Graph and register facts including incoming MPR alternatives.
    pub fn ordinary(&self) -> &RegisterAnalysis<HuC6280> {
        &self.ordinary
    }

    /// Data pieces in graph order, indexed like [RegisterAnalysis::memory_cases].
    /// Cases can overlap. The list does not imply a joint execution or an
    /// ordering of bus cycles. An invalid graph index returns `None`.
    pub fn accesses(&self, index: usize) -> Option<&[PageAccess]> {
        self.accesses.get(index).map(Vec::as_slice)
    }
}

/// A placement, mapping or data permission failed. Input indices refer
/// to the original placement, independently of graph discovery order.
#[derive(Debug, thiserror::Error)]
pub enum PageImageError {
    /// The initial map cannot identify the complete protected inventory.
    #[error(transparent)]
    Storage(#[from] StorageError),
    /// Analysis or ordinary logical authorization failed.
    #[error(transparent)]
    Image(#[from] ImageError<SemanticError>),
    /// A reachable instruction can fetch a different physical byte.
    #[error("input {input} fetch at {address:#06x} requires bus {expected:#08x}, found {actual:?}")]
    Fetch {
        /// Instruction index.
        input: usize,
        /// First affected logical byte.
        address: u32,
        /// Bus address at entry.
        expected: u32,
        /// Conflicting bus address or an unknown mapping.
        actual: Option<u32>,
    },
    /// A data access uses an unknown mapping register.
    #[error("input {input}, operand {operand} has no mapping for {logical:#06x}")]
    Missing {
        /// Instruction index.
        input: usize,
        /// Index in the logical operand list.
        operand: usize,
        /// First affected logical byte.
        logical: u32,
    },
    /// A possible mapped access failed the bus policy.
    #[error(
        "input {input}, operand {operand} {kind:?} at {logical:#06x} maps to {address:#08x}: {reason}"
    )]
    Bus {
        /// Instruction index.
        input: usize,
        /// Index in the logical operand list.
        operand: usize,
        /// First logical byte of the failing piece.
        logical: u32,
        /// Bus address of that first byte.
        address: u32,
        /// Required permission.
        kind: AccessKind,
        /// Failure in the bus policy, including any protected byte.
        reason: Reason,
    },
    /// A write would modify a byte protected by the initial map.
    #[error(
        "input {input}, operand {operand} writes {address:#06x} (bus {bus:#08x}), alias of {target} at {alias:#06x}"
    )]
    Alias {
        /// Instruction index.
        input: usize,
        /// Index in the logical operand list.
        operand: usize,
        /// Affected logical byte in the active mapping.
        address: u32,
        /// Shared byte on the CPU bus.
        bus: u32,
        /// Logical byte in the entry mapping.
        alias: u32,
        /// Original protection.
        target: StorageTarget,
    },
}

impl From<Violation> for PageImageError {
    fn from(value: Violation) -> Self {
        Self::Image(ImageError::Memory(value))
    }
}

impl PreparedImage<'_, HuC6280> {
    /// Check one independent entry. The initial pages anchor the complete
    /// inventory and logical protections. Each reachable instruction must
    /// still fetch those exact bytes. Data needs logical permission for
    /// each complete operand and bus permission for each mapped piece.
    ///
    /// Registers omitted at entry are unknown. All possible incoming banks
    /// are checked for every logical case, including at joins. Correlations
    /// may be lost. This covers the CPU bus, assuming stable backing at
    /// each bus address. The caller owns external exits, installed bytes,
    /// devices, further mirrors and interrupt behavior.
    #[doc = concat!("\n# TAM and a store through another page\n\n```rust\n",
        include_str!("../../../../examples/checked_paged_image.rs"), "\n```")]
    pub fn verify_pages(
        &self,
        entry: AnalysisPoint,
        registers: &[(RegisterLocation, u8)],
        pages: PageMap,
        logical: &Policy<'_>,
        bus: &Policy<'_>,
    ) -> Result<PagedAnalysis, PageImageError> {
        let inventory = self.map_inventory(&pages.windows(0), logical)?;
        let mut locations = vec![
            Register(Accumulator),
            Register(X),
            Register(Y),
            Register(StackPointer),
        ];
        let mut inputs: Vec<_> = registers
            .iter()
            .map(|&(r, v)| (Register(r), u32::from(v)))
            .collect();
        for (i, bank) in pages.registers().into_iter().enumerate() {
            let location = Mpr(i as u8);
            locations.push(location);
            if let Some(bank) = bank {
                inputs.push((location, u32::from(bank)));
            }
        }
        let ordinary = self.analyze_entry(entry, &locations, &inputs)?;
        let graph = ordinary.graph();
        let count = graph.facts().instructions().len();
        let mut accesses = Vec::with_capacity(count);
        for index in 0..count {
            let input = graph.input_index(index).expect("graph instruction");
            accesses.push(inventory.check_instruction(&ordinary, index, input, pages, bus)?);
        }
        Ok(PagedAnalysis { ordinary, accesses })
    }
}

// A failed proof reports the first different byte, if known.
fn verify_fetch(address: u16, expected: u32, banks: Option<&[u32]>) -> Result<(), Option<u32>> {
    let Some(banks) = banks.filter(|s| !s.is_empty()) else {
        return Err(None);
    };
    for &value in banks {
        let Ok(bank) = u8::try_from(value) else {
            return Err(None);
        };
        let actual = mapped(bank, address);
        if actual != expected {
            return Err(Some(actual));
        }
    }
    Ok(())
}

// At a binary join, equality at one predecessor cannot discharge the
// other predecessor. Compare architectural bank numbers independently.
#[cfg(kani)]
#[kani::proof]
#[kani::unwind(3)]
fn two_incoming_banks() {
    let address: u16 = kani::any();
    let original: u8 = kani::any();
    let a: u8 = kani::any();
    let b: u8 = kani::any();
    let bus = |bank| u32::from(bank) * 8192 + u32::from(address) % 8192;
    let check = |banks: Option<&[u32]>| verify_fetch(address, bus(original), banks);
    let result = check(Some(&[u32::from(a), u32::from(b)]));
    assert_eq!(result.is_ok(), a == original && b == original);
    if a != original || b != original {
        assert_eq!(result, Err(Some(bus(if a != original { a } else { b }))));
    }
    assert_eq!(check(None), Err(None));
    assert_eq!(check(Some(&[])), Err(None));
}

impl MappedImage<'_, HuC6280> {
    fn check_instruction(
        &self,
        ordinary: &RegisterAnalysis<HuC6280>,
        index: usize,
        input: usize,
        pages: PageMap,
        bus: &Policy<'_>,
    ) -> Result<Vec<PageAccess>, PageImageError> {
        let banks = |address: u32| ordinary.values_before(index, &Mpr((address >> 13) as u8));
        let bytes = self.image.spans[input];
        for address in bytes.first()..=bytes.last() {
            let expected = pages.bus(address as u16).expect("mapped inventory");
            verify_fetch(address as u16, expected, banks(address)).map_err(|actual| {
                PageImageError::Fetch {
                    input,
                    address,
                    expected,
                    actual,
                }
            })?;
        }
        let cases = ordinary
            .memory_cases(index)
            .ok_or(Violation::Missing { input })?;
        let mut data = Vec::new();
        for operands in cases.alternatives() {
            self.policy.check_operands(input, operands, |i, j, bytes| {
                self.image
                    .check_write(i, j, bytes)
                    .map_err(PageImageError::from)
            })?;
            for (operand, op) in operands.iter().enumerate() {
                let bytes = op.bytes.expect("logical policy resolved every operand");
                let mut first = bytes.first();
                while first <= bytes.last() {
                    let last = u32::from(page_end(first as u16, bytes.last() as u16));
                    let piece = ByteSpan::new(first, last - first + 1).expect("page piece");
                    let missing = || PageImageError::Missing {
                        input,
                        operand,
                        logical: first,
                    };
                    let values = banks(first)
                        .filter(|set| !set.is_empty())
                        .ok_or_else(missing)?;
                    for &value in values {
                        let bank = u8::try_from(value).map_err(|_| missing())?;
                        let access = PageAccess::new(
                            operand,
                            piece,
                            bank,
                            op.source.kind,
                            op.source.occurrence,
                        );
                        self.check_page(input, access, bus)?;
                        data.push(access);
                    }
                    first = last + 1;
                }
            }
        }
        Ok(data)
    }

    fn check_page(
        &self,
        input: usize,
        access: PageAccess,
        policy: &Policy<'_>,
    ) -> Result<(), PageImageError> {
        let PageAccess {
            operand,
            logical,
            kind,
            bus,
            ..
        } = access;
        policy
            .check(Access { kind, bytes: bus })
            .map_err(|reason| PageImageError::Bus {
                input,
                operand,
                logical: logical.first(),
                address: bus.first(),
                kind,
                reason,
            })?;
        if kind == AccessKind::Write
            && let Some((address, alias, target)) = self.conflict(Piece::bus(logical.first(), bus))
        {
            return Err(PageImageError::Alias {
                input,
                operand,
                address,
                bus: bus.first() + (address - logical.first()),
                alias,
                target,
            });
        }
        Ok(())
    }
}
