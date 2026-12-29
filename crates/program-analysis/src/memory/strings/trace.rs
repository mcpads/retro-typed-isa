//! Bus projection, complete policy checks and inter-iteration MOVS aliases.
use super::{Operand, Operation, Policy, Reason, Repeat, Role};
use crate::{alignment::Access, memory::v30::parts};
use ::v30::CodeLocation;
use typed_isa_core::{AccessKind, AccessOccurrence};

/// One contiguous part of a memory operand. A word at bus address FFFFFh
/// produces two events with the same iteration, role and starting offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    /// Zero-based index in the repeat.
    pub iteration: u16,
    /// Which index supplied the address.
    pub role: Role,
    /// Logical starting offset of the entire operand.
    pub offset: u16,
    /// Direction and byte span on the 20-bit bus.
    pub access: Access,
    /// Conditional only if a prior comparison may have stopped the repeat.
    pub occurrence: AccessOccurrence,
}

/// First unauthorized access, in CPU order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("string access {event:?} failed memory policy ({reason})")]
pub struct Failure {
    /// Rejected operand or bus portion.
    pub event: Event,
    /// Permission that failed.
    #[source]
    pub reason: Reason,
}

/// An earlier MOVS write may change the value used by a later iteration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dependency {
    /// Most recent prior write to the byte.
    pub write: Event,
    /// First read that can observe a prior write.
    pub read: Event,
    /// First affected byte of the read, in operand order.
    pub address: u32,
}

impl Repeat {
    pub(super) fn pieces(self, iteration: u16, op: Operand) -> impl Iterator<Item = Event> {
        let offset = self.offset(op.start.off, iteration);
        let at = CodeLocation {
            off: offset,
            ..op.start
        };
        let (head, tail) = parts(at, self.width, false)
            .expect("word offset checked for every reachable iteration");
        let occurrence = if self.stop.is_some() && iteration != 0 {
            AccessOccurrence::Conditional
        } else {
            AccessOccurrence::Always
        };
        std::iter::once(head).chain(tail).map(move |bytes| Event {
            iteration,
            role: op.role,
            offset,
            access: Access {
                kind: op.kind,
                bytes,
            },
            occurrence,
        })
    }

    /// Every possible access on the longest path, in order. Shorter paths
    /// are prefixes ending between iterations. The two bytes of a word are
    /// contiguous for permission checks unless the physical bus wraps.
    pub fn events(self) -> impl Iterator<Item = Event> {
        (0..self.cx).flat_map(move |i| {
            self.operands
                .into_iter()
                .flatten()
                .flat_map(move |op| self.pieces(i, op))
        })
    }

    /// Apply read, write and protection rules to every possible access.
    pub fn verify_memory(self, policy: &Policy<'_>) -> Result<(), Failure> {
        for event in self.events() {
            policy
                .check(event.access)
                .map_err(|reason| Failure { event, reason })?;
        }
        Ok(())
    }

    /// Find the first read of a byte previously written by this instruction,
    /// including partial word overlaps and aliases through different segments.
    /// A move reads before it writes. Other strings cannot have this hazard.
    pub fn first_dependency(self) -> Option<Dependency> {
        if self.operation != Operation::Move {
            return None;
        }
        let writer = self.operands[1]?;
        for read in self.events().filter(|e| e.access.kind == AccessKind::Read) {
            let bytes = read.access.bytes;
            for address in bytes.first()..=bytes.last() {
                if let Some(j) = prior_writer(
                    writer.start,
                    self.width,
                    self.backward,
                    address,
                    read.iteration,
                ) {
                    let write = self
                        .pieces(j, writer)
                        .find(|e| {
                            (e.access.bytes.first()..=e.access.bytes.last()).contains(&address)
                        })
                        .expect("writer reaches the selected bus byte");
                    return Some(Dependency {
                        write,
                        read,
                        address,
                    });
                }
            }
        }
        None
    }
}

// Invert the bus projection, then the DI progression. Byte strides cannot
// cycle within CX. Word strides preserve parity and may visit a byte twice.
pub(super) fn prior_writer(
    start: CodeLocation,
    width: u8,
    backward: bool,
    address: u32,
    before: u16,
) -> Option<u16> {
    let relative = address.wrapping_sub(u32::from(start.seg) << 4) & 0xfffff;
    let byte = u16::try_from(relative).ok()?;
    let lane = (byte ^ start.off) & u16::from(width - 1);
    let off = byte.checked_sub(lane)?;
    let distance = if backward {
        start.off.wrapping_sub(off)
    } else {
        off.wrapping_sub(start.off)
    };
    let first = distance / u16::from(width);
    if width == 2 && first + 0x8000 < before {
        return Some(first + 0x8000);
    }
    (first < before).then_some(first)
}
