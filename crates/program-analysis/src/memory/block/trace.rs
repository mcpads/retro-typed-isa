use super::{Block, Exit};
use crate::{ByteSpan, alignment::Access};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence,
};

/// HuC6280 temporary register slot in push order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    /// First push.
    Y,
    /// Second push.
    A,
    /// Third push.
    X,
}

/// Position of a byte access in a complete instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Temporary push before any payload traffic.
    Save(Saved),
    /// Zero-based iteration.
    Payload(u32),
    /// Temporary pull after the last payload byte.
    Restore(Saved),
}

/// One byte on the longest possible execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    /// Transfer index or temporary stack operation.
    pub phase: Phase,
    /// Read or write at a logical CPU byte address.
    pub access: Access,
    /// Whether earlier comparisons can prevent this event.
    pub occurrence: AccessOccurrence,
}

impl Event {
    fn new(phase: Phase, kind: AccessKind, address: u32, occurrence: AccessOccurrence) -> Self {
        let bytes = ByteSpan::new(address, 1).expect("one byte");
        Self {
            phase,
            access: Access { kind, bytes },
            occurrence,
        }
    }
}

/// A read and a strictly earlier write to the same logical byte.
/// Repeated writes may intervene. This reports the earliest writer,
/// without making any claim about the value read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dependency {
    /// Earlier write from a payload or temporary save.
    pub writer: Event,
    /// Later read of that logical byte.
    pub reader: Event,
}

impl Block {
    fn saves(self) -> impl DoubleEndedIterator<Item = Event> {
        let sp = match self.end {
            Exit::HuC6280 { sp } => Some(sp),
            _ => None,
        };
        sp.into_iter().flat_map(|sp| {
            [(0, Saved::Y), (1, Saved::A), (2, Saved::X)]
                .into_iter()
                .map(move |(i, reg)| {
                    let address = 0x2100 | u32::from(sp.wrapping_sub(i));
                    Event::new(Phase::Save(reg), Write, address, AccessOccurrence::Always)
                })
        })
    }

    /// All possible single-byte events in order, including stack saves
    /// and restores. Every legal shorter search is a prefix of this stream.
    pub fn events(self) -> impl Iterator<Item = Event> {
        let payload = (0..self.limit).flat_map(move |i| {
            let s = self.step(i).expect("iteration within limit");
            let phase = Phase::Payload(i);
            let read = Event::new(phase, Read, s.read, s.occurrence);
            let write = s.write.map(|a| Event::new(phase, Write, a, s.occurrence));
            std::iter::once(read).chain(write)
        });
        let restores = self.saves().rev().map(|mut e| {
            let Phase::Save(reg) = e.phase else {
                unreachable!()
            };
            e.phase = Phase::Restore(reg);
            e.access.kind = Read;
            e
        });
        self.saves().chain(payload).chain(restores)
    }

    // Resolve one read independently of the scan order. Saves precede
    // all payload events and are exempt only at their own restore.
    pub(super) fn prior_write(self, reader: Event) -> Option<Event> {
        let dst = self.destination?;
        let earlier = if let Phase::Payload(i) = reader.phase {
            if let Some(writer) = self.saves().find(|e| e.access.bytes == reader.access.bytes) {
                return Some(writer);
            }
            i
        } else {
            self.limit
        };
        let address = reader.access.bytes.first();
        let j = dst.first(address).filter(|&j| j < earlier)?;
        Some(Event::new(
            Phase::Payload(j),
            Write,
            address,
            AccessOccurrence::Always,
        ))
    }

    /// First read after a write to its address. Ignore each restore's
    /// intended save, but report payload writes that can corrupt it.
    /// Search in transfer order with constant auxiliary storage.
    pub fn first_dependency(self) -> Option<Dependency> {
        self.destination?;
        self.events()
            .filter(|e| e.access.kind == Read)
            .find_map(|reader| {
                self.prior_write(reader)
                    .map(|writer| Dependency { writer, reader })
            })
    }
}
