//! NMOS 6502 logical addresses before machine-specific mirroring.
//! MOS MCS6500 Programming Manual, stack and indexed addressing.
use super::{AddressingMode, MemoryAddress, Operand, RegisterLocation, StorageRelation};
use StorageRelation::{Disjoint, Overlapping, Same, Unknown};

pub(super) fn memory_relation(left: MemoryAddress, right: MemoryAddress) -> StorageRelation {
    use MemoryAddress::UnstableStore;
    if matches!(left, UnstableStore { .. }) || matches!(right, UnstableStore { .. }) {
        return Unknown;
    }
    if left == right {
        return Same;
    }
    match (fixed(left), fixed(right)) {
        (Some(a), Some(b)) => compare(a, b),
        (Some(bytes), None) => against_fixed(bytes, right),
        (None, Some(bytes)) => against_fixed(bytes, left),
        (None, None) => match (Indexed::new(left), Indexed::new(right)) {
            (Some(a), Some(b)) => a.relation(b),
            _ => Unknown,
        },
    }
}

fn fixed(m: MemoryAddress) -> Option<[u16; 2]> {
    match m {
        MemoryAddress::Direct(n) => Some([n, n]),
        _ => m.pointer_bytes(None),
    }
}

// A single byte occupies both entries. A pointer uses low, high order.
fn compare<T: Eq>(a: [T; 2], b: [T; 2]) -> StorageRelation {
    if a == b {
        Same
    } else if a.iter().any(|n| b.contains(n)) {
        Overlapping
    } else {
        Disjoint
    }
}

fn against_fixed(bytes: [u16; 2], other: MemoryAddress) -> StorageRelation {
    match Indexed::new(other) {
        Some(indexed) if bytes.iter().all(|&b| !indexed.contains(b)) => Disjoint,
        _ => Unknown,
    }
}

// All possible bytes are in one 256-byte window, including an
// absolute operand wrapping past $FFFF. Within a window the incoming
// index rotates the byte offsets modulo 256.
struct Indexed {
    first: u16,
    index: RegisterLocation,
    offsets: [u8; 2],
}

impl Indexed {
    fn new(m: MemoryAddress) -> Option<Self> {
        use AddressingMode::*;
        use MemoryAddress::*;
        use RegisterLocation::*;
        let (first, index, offsets) = match m {
            Effective {
                mode: ZeroPageX,
                operand: Operand::Byte(n),
            } => (0, X, [n, n]),
            Effective {
                mode: ZeroPageY,
                operand: Operand::Byte(n),
            } => (0, Y, [n, n]),
            Effective {
                mode: AbsoluteX,
                operand: Operand::Word(n),
            } => (n, X, [0, 0]),
            Effective {
                mode: AbsoluteY,
                operand: Operand::Word(n),
            } => (n, Y, [0, 0]),
            Pointer {
                mode: ZeroPageIndexedIndirectX,
                operand: Operand::Byte(n),
            } => (0, X, [n, n.wrapping_add(1)]),
            Stack => (0x100, StackPointer, [0, 0]),
            StackRelative(n) => (0x100, StackPointer, [n as u8; 2]),
            _ => return None,
        };
        Some(Self {
            first,
            index,
            offsets,
        })
    }

    fn contains(&self, addr: u16) -> bool {
        addr.wrapping_sub(self.first) < 256
    }

    fn relation(&self, other: Self) -> StorageRelation {
        if !self.contains(other.first) && !other.contains(self.first) {
            return Disjoint;
        }
        if self.index != other.index {
            return Unknown;
        }
        if self.first == other.first {
            return compare(self.offsets, other.offsets);
        }
        // Different windows can diverge on page carry, but a common
        // index preserves unequal low bytes for every possible value.
        let low = |s: &Self| s.offsets.map(|n| n.wrapping_add(s.first as u8));
        if compare(low(self), low(&other)) == Disjoint {
            Disjoint
        } else {
            Unknown
        }
    }
}
