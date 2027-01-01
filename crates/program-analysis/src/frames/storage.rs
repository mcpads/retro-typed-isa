//! Map a checked peak to its byte reservation and final stack pointer.
//! See verification/stack-storage.md for the architectural conventions.
use crate::{ByteSpan, memory::StorageError};

/// Bytes that must be reserved for one invocation and its declared
/// descendants. Ranges use bus addresses, including bank zero on W65C816.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StackReservation {
    /// Additional storage below the incoming return record, including
    /// all live nested records. None if the structural peak is zero.
    pub private: Option<ByteSpan>,
    /// The entry's own return record. None for a link register.
    pub incoming: Option<ByteSpan>,
    /// Architectural SP after the normal return, including the full A7
    /// value on MC68000.
    pub returned_sp: u32,
}

/// Other storage involved in a stack overlap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackTarget {
    /// A different byte of the same stack reservation.
    Stack,
    /// An instruction index in the concatenated routine inventories.
    Code(usize),
    /// An index in the caller's protected spans.
    Protected(usize),
}

/// Why an entry's stack reservation could not be established.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StackError {
    /// No such entry in the verified set.
    #[error("unknown stack entry {0}")]
    UnknownRoutine(usize),
    /// The architectural SP violates the entry alignment.
    #[error("entry SP {sp:#010x} requires alignment {alignment}")]
    Alignment {
        /// Supplied architectural pointer.
        sp: u32,
        /// Required byte alignment.
        alignment: u32,
    },
    /// Entry, deepest or returned SP would be outside the stack domain.
    #[error("stack pointer outside the nonwrapping stack domain")]
    Range,
    /// At least one byte of this span is outside the declared allocation.
    #[error("stack reservation {bytes:?} outside the allocation")]
    Outside {
        /// Private bytes or incoming record that would not fit.
        bytes: ByteSpan,
    },
    /// A protected range, by input index, is outside the CPU bus.
    #[error("protected span {0} outside the bus address space")]
    ProtectedAddress(usize),
    /// Invalid windows, an unmapped byte or overlapping code storage.
    #[error(transparent)]
    Storage(#[from] StorageError),
    /// Two bytes would occupy the same storage, possibly through a mirror.
    #[error("stack byte {address:#010x} overlaps {target:?} at {other:#010x}")]
    Alias {
        /// Bus address in the reservation.
        address: u32,
        /// Bus address in the other region.
        other: u32,
        /// Identity of the other region.
        target: StackTarget,
    },
}

// Only the profile issuing a routine certificate selects these fields.
#[derive(Clone, Copy, Debug)]
pub(super) struct StackConvention {
    first: u32,
    last: u32,
    bus_last: u32,
    record: u32,
    next_free: bool,
    pointer_mask: u32,
}

impl StackConvention {
    #[cfg(feature = "arm7tdmi")]
    pub(super) const ARM: Self = Self {
        first: 0,
        last: u32::MAX,
        bus_last: u32::MAX,
        record: 0,
        next_free: false,
        pointer_mask: u32::MAX,
    };

    #[cfg(feature = "m68000-core")]
    pub(super) const MC68000: Self = Self {
        first: 0,
        last: 0xff_ffff,
        bus_last: 0xff_ffff,
        record: 4,
        next_free: false,
        pointer_mask: 0xff_ffff,
    };

    #[cfg(feature = "z80-core")]
    pub(super) const Z80: Self = Self {
        first: 0,
        last: 0xffff,
        bus_last: 0xffff,
        record: 2,
        next_free: false,
        pointer_mask: u32::MAX,
    };

    #[cfg(feature = "w65c816")]
    pub(super) fn w65c816(emulation: bool, long: bool) -> Self {
        Self {
            first: if emulation { 0x100 } else { 0 },
            last: if emulation { 0x1ff } else { 0xffff },
            bus_last: 0xff_ffff,
            record: if long { 3 } else { 2 },
            next_free: true,
            pointer_mask: u32::MAX,
        }
    }

    pub(super) fn reserve(
        self,
        sp: u32,
        peak: u32,
        alignment: u32,
        area: ByteSpan,
        protected: &[ByteSpan],
    ) -> Result<StackReservation, StackError> {
        if !sp.is_multiple_of(alignment) {
            return Err(StackError::Alignment { sp, alignment });
        }
        let p = sp & self.pointer_mask;
        let low = p.checked_sub(peak).ok_or(StackError::Range)?;
        let high = p.checked_add(self.record).ok_or(StackError::Range)?;
        if low < self.first || high > self.last {
            return Err(StackError::Range);
        }
        // Only W65C816 points to the next free slot. Its SP and both
        // endpoints above already fit in 16 bits.
        let bias = u32::from(self.next_free);
        let private = ByteSpan::new(low + bias, peak);
        let incoming = ByteSpan::new(p + bias, self.record);
        for bytes in [private, incoming].into_iter().flatten() {
            if !area.contains(bytes) {
                return Err(StackError::Outside { bytes });
            }
        }
        if let Some(i) = protected.iter().position(|r| r.last() > self.bus_last) {
            return Err(StackError::ProtectedAddress(i));
        }
        Ok(StackReservation {
            private,
            incoming,
            returned_sp: sp.checked_add(self.record).ok_or(StackError::Range)?,
        })
    }
}

#[cfg(all(
    kani,
    feature = "arm7tdmi",
    feature = "m68000-core",
    feature = "w65c816",
    feature = "z80-core"
))]
mod proofs;
