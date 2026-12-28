//! W65C816S §§3.5, 7.1 and Table 5-7. Distinguish the in-flight
//! address counter from the final value of S after an emulation transfer.
use super::*;
use StackWrap::*;

/// Counter used for consecutive stack bytes in bank zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackWrap {
    /// A 16-bit offset in bank zero.
    BankZero,
    /// Only the low byte changes. The high byte stays $01.
    PageOne,
    /// PLB in emulation. At S=$01ff the manual and hardware reports
    /// disagree on whether to read $0100 or $0200.
    PlbBoundary,
}

pub(super) fn access(
    instruction: &Instruction,
    mode: CpuMode,
    accesses: &mut Vec<LocationAccess<Location>>,
    kind: AccessKind,
    len: u8,
) {
    use Mnemonic::*;
    let wrap = match (mode, instruction.mnemonic) {
        (CpuMode::Native(_), _) | (_, Jsl | Pea | Pei | Per | Phd | Pld | Rtl) => BankZero,
        (_, Jsr) if instruction.mode == AddressingMode::AbsoluteIndexedIndirectX => BankZero,
        (_, Plb) => PlbBoundary,
        _ => PageOne,
    };
    let offset = match kind {
        AccessKind::Read => 1,
        AccessKind::Write => 1 - len as i8,
    };
    let address = if offset == 0 {
        MemoryAddress::Stack
    } else {
        MemoryAddress::StackTransfer { offset, wrap }
    };
    read_register(accesses, RegisterLocation::StackPointer);
    write_register(accesses, RegisterLocation::StackPointer);
    access_memory(accesses, address, len, kind, AccessOccurrence::Always);
}

impl MemoryLocation {
    /// Offset of the first byte in ascending address order from the
    /// incoming S, with the rule for wrapping across the end of a page
    /// or bank. Includes explicit d,S data and (d,S),Y pointer reads.
    pub fn stack_offset(&self) -> Option<(i16, StackWrap)> {
        use AddressingMode::*;
        match self.address {
            MemoryAddress::Stack => Some((0, BankZero)),
            MemoryAddress::StackTransfer { offset, wrap } => Some((offset.into(), wrap)),
            MemoryAddress::Effective {
                mode: StackRelative,
                operand: Operand::Byte(d),
            }
            | MemoryAddress::Pointer {
                mode: StackRelativeIndirectIndexedY,
                operand: Operand::Byte(d),
            } => Some((d.into(), BankZero)),
            _ => None,
        }
    }
}

pub(super) fn relation(left: &MemoryLocation, right: &MemoryLocation) -> Option<StorageRelation> {
    let (a, x) = left.stack_offset()?;
    let (b, y) = right.stack_offset()?;
    let l = a..a + i16::from(left.byte_len);
    let r = b..b + i16::from(right.byte_len);
    let compare = |x, y| match (x, y) {
        (PageOne, BankZero) => mixed(l.clone(), r.clone()),
        (BankZero, PageOne) => mixed(r.clone(), l.clone()),
        // No relative displacement differs by the size of its ring.
        _ if l == r => StorageRelation::Same,
        _ if l.end <= r.start || r.end <= l.start => StorageRelation::Disjoint,
        _ => StorageRelation::Overlapping,
    };
    // Keep only the conclusions shared by both PLB interpretations.
    let resolve = |wrap, fallback| if wrap == PlbBoundary { fallback } else { wrap };
    let result = |choice| compare(resolve(x, choice), resolve(y, choice));
    let manual = result(PageOne);
    Some(
        if (x == PlbBoundary || y == PlbBoundary) && result(BankZero) != manual {
            StorageRelation::Unknown
        } else {
            manual
        },
    )
}

fn mixed(page: std::ops::Range<i16>, bank: std::ops::Range<i16>) -> StorageRelation {
    use StorageRelation::*;
    // Subtract S from both operands. A page byte at offset d then
    // changes only where S.low+d crosses a multiple of 256. Check
    // the first point of every resulting interval, at most five.
    let at = |s: i16| {
        let count = page
            .clone()
            .filter(|&d| bank.contains(&((s + d).rem_euclid(256) - s)))
            .count();
        if count == 0 {
            Disjoint
        } else if count == page.len() && count == bank.len() {
            Same
        } else {
            Overlapping
        }
    };
    let first = at(0);
    for d in page.clone() {
        let boundary = (-d).rem_euclid(256);
        if boundary != 0 && at(boundary) != first {
            return Unknown;
        }
    }
    first
}
