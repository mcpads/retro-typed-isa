//! WDC W65C816S §§3.5, 7.1–7.3 and Table 5-7. Data operands may
//! carry into the next bank. Page and stack addressing use bank zero.
use super::{Error, MemoryProfile, Operand, Parts, collect};
use crate::{ByteSpan, RegisterAnalysis, RegisterProfile};
use typed_isa_core::AccessKind;
use w65c816::{
    AddressingMode::{self as Mode, *},
    AnalysisPoint, CpuMode, InstructionForm, Location, MemoryAddress, MemoryLocation, Mnemonic,
    Operand as Arg, RegisterLocation as Reg,
};

const PAGE: u32 = 0xff;
const BANK: u32 = 0xffff;
const SPACE: u32 = 0xff_ffff;

// A single architectural transfer is at most four bytes. Split at the
// actual wrap boundary, never grant access to the gap between the parts.
fn spans(start: u32, len: u8, mask: u32) -> Result<Parts, Error> {
    let width = u32::from(len);
    let room = mask - (start & mask) + 1;
    let first = ByteSpan::new(start, width.min(room)).ok_or(Error::InvalidLayout)?;
    let second = if width > room {
        Some(ByteSpan::new(start & !mask, width - room).ok_or(Error::Overflow)?)
    } else {
        None
    };
    Ok((first, second))
}

struct AddressInputs<F> {
    form: InstructionForm,
    mode: CpuMode,
    program_bank: u8,
    read: F,
}

impl<F: Fn(Reg) -> Option<u32>> AddressInputs<F> {
    fn reg(&self, r: Reg) -> Result<u32, Error> {
        (self.read)(r).ok_or(Error::Unresolved)
    }

    fn index(&self, mode: Mode) -> Result<u32, Error> {
        let width = self.mode.widths().index;
        match mode {
            AbsoluteX
            | AbsoluteLongX
            | AbsoluteIndexedIndirectX
            | DirectPageX
            | DirectPageIndexedIndirectX => self.reg(Reg::X(width)),
            AbsoluteY | DirectPageY => self.reg(Reg::Y(width)),
            Absolute
            | DirectPage
            | DirectPageIndirect
            | DirectPageIndirectLong
            | DirectPageIndirectIndexedY
            | DirectPageIndirectLongIndexedY => Ok(0),
            _ => Err(Error::Unsupported),
        }
    }

    fn direct(&self, mode: Mode, offset: u8, len: u8) -> Result<Parts, Error> {
        let d = self.reg(Reg::DirectPage)?;
        let add = u32::from(offset) + self.index(mode)?;
        let sum = d + add;
        let emulation = self.mode == CpuMode::Emulation;
        // §7.2. Aligned direct pages in emulation wrap at the end of
        // the page except for the long pointers and PEI.
        if emulation
            && d & PAGE == 0
            && self.form.mnemonic != Mnemonic::Pei
            && !matches!(
                mode,
                DirectPageIndirectLong | DirectPageIndirectLongIndexedY
            )
        {
            return spans(d | (add & PAGE), len, PAGE);
        }
        // The hardware supplement reports that the high byte of (d,X)
        // can stay on the previous page with DL != 0. Do not select a
        // silicon revision's disputed address here.
        if emulation && mode == DirectPageIndexedIndirectX && (sum & PAGE == PAGE || sum > BANK) {
            return Err(Error::Unsupported);
        }
        spans(sum & BANK, len, BANK)
    }

    fn stack(&self, kind: AccessKind, len: u8) -> Result<Parts, Error> {
        use Mnemonic::*;
        let s = self.reg(Reg::StackPointer)?;
        let emulation = self.mode == CpuMode::Emulation;
        // See the undocumented behavior notes at
        // https://github.com/gilyon/snes-tests/tree/main/cputest
        if emulation && self.form.mnemonic == Plb && s == 0x1ff {
            return Err(Error::Unsupported);
        }
        let page = emulation
            && !matches!(self.form.mnemonic, Jsl | Pea | Pei | Per | Phd | Pld | Rtl)
            && !(self.form.mnemonic == Jsr && self.form.mode == AbsoluteIndexedIndirectX);
        let first = match kind {
            AccessKind::Read => s + 1,
            AccessKind::Write => s.wrapping_sub(u32::from(len) - 1),
        };
        if page {
            spans(0x100 | (first & PAGE), len, PAGE)
        } else {
            spans(first & BANK, len, BANK)
        }
    }

    fn resolve(&self, m: &MemoryLocation, kind: AccessKind) -> Result<Parts, Error> {
        use MemoryAddress::*;
        let len = m.byte_len();
        if let Some(start) = m.fixed_address() {
            return spans(start, len, SPACE);
        }
        match m.address() {
            Effective {
                mode: mode @ (Absolute | AbsoluteX | AbsoluteY),
                operand: Arg::Word(base),
            } => {
                let addr =
                    (self.reg(Reg::DataBank)? << 16) + u32::from(*base) + self.index(*mode)?;
                spans(addr & SPACE, len, SPACE)
            }
            Effective {
                mode: AbsoluteLongX,
                operand: Arg::Long(base),
            } => spans((base + self.index(AbsoluteLongX)?) & SPACE, len, SPACE),
            Effective {
                mode: mode @ (DirectPage | DirectPageX | DirectPageY),
                operand: Arg::Byte(d),
            } => self.direct(*mode, *d, len),
            Pointer {
                mode: AbsoluteIndexedIndirectX,
                operand: Arg::Word(base),
            } => {
                let pc = (u32::from(*base) + self.index(AbsoluteIndexedIndirectX)?) & BANK;
                spans((u32::from(self.program_bank) << 16) | pc, len, BANK)
            }
            Effective {
                mode: StackRelative,
                operand: Arg::Byte(d),
            }
            | Pointer {
                mode: StackRelativeIndirectIndexedY,
                operand: Arg::Byte(d),
            } => spans(
                (self.reg(Reg::StackPointer)? + u32::from(*d)) & BANK,
                len,
                BANK,
            ),
            Pointer {
                mode,
                operand: Arg::Byte(d),
            } => self.direct(*mode, *d, len),
            Stack => self.stack(kind, len),
            // Unknown indirect data and fixed pointer fetches for which
            // the profile deliberately leaves a bank edge unresolved.
            Effective { .. } | Pointer { .. } => Err(Error::Unresolved),
            // A single byte cannot bound an entire repeating block move.
            BlockSource { .. } | BlockDestination { .. } | Vector { .. } => Err(Error::Unsupported),
        }
    }
}

fn operands<'a, S>(
    a: &'a RegisterAnalysis<S>,
    index: usize,
    read: impl Fn(&Location) -> Option<u32>,
) -> Option<Vec<Operand<'a, Location>>>
where
    S: RegisterProfile<
            Location = Location,
            Instruction = w65c816::Instruction,
            AnalysisPoint = AnalysisPoint,
            CodeLocation = w65c816::CodeLocation,
        >,
{
    let item = a.graph.facts().instructions().get(index)?;
    let inputs = AddressInputs {
        form: a.retained_instruction(index)?.form(),
        mode: item.point.mode().expect("validated W65C816 point"),
        program_bank: item.point.location().bank(),
        read: |r| read(&Location::Register(r)),
    };
    Some(collect(&item.semantics.location_accesses, |access| {
        let Location::Memory(m) = &access.location else {
            return None;
        };
        Some(inputs.resolve(m, access.kind))
    }))
}

macro_rules! profiles {
    ($($profile:ty),+) => {$(
        impl MemoryProfile for $profile {
            fn operands_with<'a>(
        a: &'a RegisterAnalysis<Self>,
        index: usize,
        read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, Self::Location>>> {
                operands(a, index, read)
            }
        }
    )+};
}

profiles!(
    w65c816::W65C816M8X8,
    w65c816::W65C816M8X16,
    w65c816::W65C816M16X8,
    w65c816::W65C816M16X16
);

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(5)]
fn split_bytes() {
    let start = kani::any::<u32>() & 0x00ff_ffff;
    let n = 1 + (kani::any::<u8>() & 3);
    let bits = match kani::any::<u8>() {
        0 => 8,
        1 => 16,
        _ => 24,
    };
    let period = 1u32 << bits;
    let (first, second) = spans(start, n, period - 1).unwrap();
    let count = |part: ByteSpan| part.last() - part.first() + 1;
    assert_eq!(count(first) + second.map_or(0, count), u32::from(n));
    assert_eq!(second.is_some(), start % period + u32::from(n) > period);
    for i in 0..u32::from(n) {
        let actual = if i < count(first) {
            first.first() + i
        } else {
            second.unwrap().first() + (i - count(first))
        };
        assert_eq!(actual, start / period * period + (start + i) % period);
    }
}
