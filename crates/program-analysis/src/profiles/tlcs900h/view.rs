//! Physical views of the Toshiba register map, CPU900H-5, -10, -42 and
//! -45. Compact byte selectors put W before A, but A is the low byte.
//! Never carry a relative selector across a change of RFP.
use ::tlcs900h::{
    CurrentBank::{self, Known, Unknown},
    CurrentRegister, GeneralRegister,
    ImplicitState::StackPointer,
    Location as L,
    OperandSize::{self as Size, Byte, Long, Word},
    RegisterEncoding as Encoding,
    RegisterLocation::{Current, Extended},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct View {
    code: u8,
    size: Size,
}

pub(crate) const SP: View = View {
    code: 0xfc,
    size: Long,
};

impl View {
    pub(crate) fn fixed(l: &L) -> Option<Self> {
        match *l {
            L::Register(Current {
                bank,
                register,
                size,
            }) => Self::current(bank, register, size),
            L::Register(Extended { register, size }) => Self::extended(Unknown, register, size),
            L::Implicit(StackPointer) => Some(SP),
            _ => None,
        }
    }

    pub(crate) fn current(bank: CurrentBank, r: CurrentRegister, size: Size) -> Option<Self> {
        let index = r.index();
        let offset = match size {
            Byte => 4 * (index / 2) + (1 - index % 2),
            Word | Long => 4 * index,
        };
        let code = match bank {
            Known(4..) => return None,
            _ if offset >= 16 => 0xe0 + offset,
            Known(b) => b * 16 + offset,
            Unknown => return None,
        };
        Some(Self { code, size })
    }

    pub(super) fn extended(bank: CurrentBank, r: GeneralRegister, size: Size) -> Option<Self> {
        if !r.supports(size) {
            return None;
        }
        let code = match (r.code(), bank) {
            (c @ (0..=0x3f | 0xf0..=0xff), _) => c,
            (c @ 0xd0..=0xdf, Known(b @ 0..=3)) => 16 * ((b + 3) % 4) + (c & 15),
            (c @ 0xe0..=0xef, Known(b @ 0..=3)) => 16 * b + (c & 15),
            _ => return None,
        };
        Some(Self { code, size })
    }

    pub(crate) fn selected(bank: CurrentBank, r: Encoding, size: Size) -> Option<Self> {
        match r {
            Encoding::Current(r) => Self::current(bank, r, size),
            Encoding::Extended(r) => Self::extended(bank, r, size),
        }
    }

    // Exactly one input spelling per physical long register. Narrow views
    // can be tracked and projected, never independently supplied.
    pub(super) fn input(bank: CurrentBank, l: &L) -> bool {
        let Some(view) = Self::fixed(l) else {
            return false;
        };
        if view.size != Long {
            return false;
        }
        match *l {
            L::Implicit(StackPointer) => true,
            L::Register(Current { bank: b, .. }) => view != SP && bank == b,
            L::Register(Extended { .. }) => view.code < 0x40 && bank != Known(view.code / 16),
            _ => false,
        }
    }

    pub(super) fn same_parent(self, other: Self) -> bool {
        self.code / 4 == other.code / 4
    }

    pub(super) fn may_share_current(
        self,
        bank: CurrentBank,
        r: CurrentRegister,
        size: Size,
    ) -> bool {
        // An unbound bank cannot alias a fixed index register or XSP.
        Self::current(bank, r, size).map_or(self.code < 0x40, |v| self.same_parent(v))
    }

    pub(crate) fn mask(self) -> u32 {
        match self.size {
            Byte => 0xff,
            Word => 0xffff,
            Long => u32::MAX,
        }
    }

    // Reverse the map only for the views available as compact operands.
    fn compact(self) -> Option<CurrentRegister> {
        let offset = self.code & 15;
        let index = match self.size {
            Byte if self.code < 0x40 && offset % 4 < 2 => 2 * (offset / 4) + 1 - offset % 4,
            Word | Long if offset % 4 == 0 => offset / 4 + if self.code >= 0xf0 { 4 } else { 0 },
            _ => return None,
        };
        CurrentRegister::new(index).ok()
    }

    fn exact(self, read: &impl Fn(&L) -> Option<u32>) -> Option<u32> {
        if self == SP
            && let Some(n) = read(&L::Implicit(StackPointer))
        {
            return Some(n);
        }
        let register = GeneralRegister::new(self.code).ok()?;
        if let Some(n) = read(&L::Register(Extended {
            register,
            size: self.size,
        })) {
            return Some(n);
        }
        let register = self.compact()?;
        let get = |bank| {
            read(&L::Register(Current {
                bank,
                register,
                size: self.size,
            }))
        };
        if self.code < 0x40 {
            get(Known(self.code / 16))
        } else {
            // A tracked XIX through XSP keeps its original bank tag
            // even if the instruction's bank has since changed.
            get(Unknown).or_else(|| (0..4).find_map(|b| get(Known(b))))
        }
    }

    pub(crate) fn read(self, read: &impl Fn(&L) -> Option<u32>) -> Option<u32> {
        if let Some(n) = self.exact(read) {
            return (n <= self.mask()).then_some(n);
        }
        for size in [Word, Long] {
            if size <= self.size {
                continue;
            }
            let parent = Self {
                code: self.code & !(size.byte_len() as u8 - 1),
                size,
            };
            if let Some(n) = parent.exact(read) {
                return (n <= parent.mask())
                    .then(|| (n >> (8 * (self.code - parent.code))) & self.mask());
            }
        }
        None
    }

    // Natural alignment makes overlapping views nested. A narrow write
    // still needs the incoming bits of every untouched byte.
    pub(crate) fn merge(
        self,
        write: Self,
        value: u32,
        read: &impl Fn(&L) -> Option<u32>,
    ) -> Option<u32> {
        if !self.same_parent(write)
            || self.code.abs_diff(write.code) as usize >= self.size.max(write.size).byte_len()
        {
            return None;
        }
        if self.size <= write.size {
            let shift = 8 * self.code.checked_sub(write.code)?;
            return Some((value >> shift) & self.mask());
        }
        let shift = 8 * write.code.checked_sub(self.code)?;
        let mask = write.mask() << shift;
        Some((self.read(read)? & !mask) | ((value << shift) & mask))
    }
}
