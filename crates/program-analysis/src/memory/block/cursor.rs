//! A stream stays inside the supplied ring. All masks select the low
//! byte or low word, including a full 16-bit HuC6280 logical address.
use crate::ByteSpan;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Motion {
    Up,
    Down,
    #[cfg(feature = "huc6280")]
    Alternate,
    #[cfg(feature = "huc6280")]
    Fixed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Cursor {
    pub start: u32,
    pub mask: u32,
    pub motion: Motion,
}

impl Cursor {
    #[cfg(any(feature = "z80-core", feature = "huc6280"))]
    pub fn word(start: u16, motion: Motion) -> Self {
        Self {
            start: start.into(),
            mask: 0xffff,
            motion,
        }
    }

    pub fn address(self, i: u32) -> u32 {
        let low = match self.motion {
            Motion::Up => self.start.wrapping_add(i),
            Motion::Down => self.start.wrapping_sub(i),
            #[cfg(feature = "huc6280")]
            Motion::Alternate => self.start.wrapping_add(i & 1),
            #[cfg(feature = "huc6280")]
            Motion::Fixed => self.start,
        };
        (self.start & !self.mask) | (low & self.mask)
    }

    // First visit on the unbounded stream. The caller checks the count.
    pub fn first(self, address: u32) -> Option<u32> {
        if (address ^ self.start) & !self.mask != 0 {
            return None;
        }
        let distance = address.wrapping_sub(self.start) & self.mask;
        match self.motion {
            Motion::Up => Some(distance),
            Motion::Down => Some(self.start.wrapping_sub(address) & self.mask),
            #[cfg(feature = "huc6280")]
            Motion::Alternate => (distance <= 1).then_some(distance),
            #[cfg(feature = "huc6280")]
            Motion::Fixed => (distance == 0).then_some(0),
        }
    }

    // Sort unique bytes into at most two runs, independent of iteration count.
    pub fn ranges(self, count: u32) -> [Option<ByteSpan>; 2] {
        let size = self.mask + 1;
        let base = self.start & !self.mask;
        let len = match self.motion {
            Motion::Up | Motion::Down => count.min(size),
            #[cfg(feature = "huc6280")]
            Motion::Alternate => count.min(2),
            #[cfg(feature = "huc6280")]
            Motion::Fixed => 1,
        };
        if len == size {
            return [ByteSpan::new(base, size), None];
        }
        let low = if self.motion == Motion::Down {
            self.address(len - 1)
        } else {
            self.start
        };
        let room = base + size - low;
        if len <= room {
            [ByteSpan::new(low, len), None]
        } else {
            [ByteSpan::new(base, len - room), ByteSpan::new(low, room)]
        }
    }
}
