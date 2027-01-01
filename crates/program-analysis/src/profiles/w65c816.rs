use super::RegisterProfile;
use ::w65c816 as w;

// WDC §§2.7 and 7.20. In M8 the hidden B byte still supplies a wide
// index or a transfer from C. In X8 the upper index bytes are zero.
fn transfer(
    i: &w::Instruction,
    mode: w::CpuMode,
    location: &w::Location,
    read: impl Fn(&w::Location) -> Option<u32>,
) -> Option<u32> {
    use w::{
        AccumulatorView::{Full, High, Low},
        Location::Register,
        Mnemonic::*,
        RegisterLocation::*,
        Width::{Eight, Sixteen},
    };
    let widths = mode.widths();
    let mask = |width| if width == Eight { 0xff } else { 0xffff };
    let acc = |width| {
        if let Some(c) = read(&Register(Accumulator(Full))) {
            return Some(c & mask(width));
        }
        let a = read(&Register(Accumulator(Low)))? & 0xff;
        Some(if width == Eight {
            a
        } else {
            let b = read(&Register(Accumulator(High)))? & 0xff;
            (b << 8) | a
        })
    };
    let index = |reg: fn(w::Width) -> w::RegisterLocation, dest| {
        let src = if dest == Eight { Eight } else { widths.index };
        let n = read(&Register(reg(src))).or_else(|| read(&Register(reg(Sixteen))))?;
        Some(n & mask(src))
    };
    let stack = |n| {
        if mode == w::CpuMode::Emulation {
            0x100 | (n & 0xff)
        } else {
            n & 0xffff
        }
    };
    match (i.mnemonic, location) {
        (Cmp | Cpx | Cpy, w::Location::Status(flag)) if i.mode == w::AddressingMode::Immediate => {
            let (left, width) = match i.mnemonic {
                Cmp => (acc(widths.accumulator)?, widths.accumulator),
                Cpx => (index(X, widths.index)?, widths.index),
                _ => (index(Y, widths.index)?, widths.index),
            };
            let (right, sign) = match (width, &i.operand) {
                (Eight, w::Operand::Byte(n)) => (u32::from(*n), 0x80),
                (Sixteen, w::Operand::Word(n)) => (u32::from(*n), 0x8000),
                _ => return None,
            };
            super::compare_flags::wdc_cmp(*flag, left, right, sign)
        }
        (Clc, w::Location::Status(w::StatusLocation::Carry))
        | (Clv, w::Location::Status(w::StatusLocation::Overflow)) => Some(0),
        (Sec, w::Location::Status(w::StatusLocation::Carry)) => Some(1),
        (Rep | Sep, w::Location::Status(flag)) => {
            use w::StatusLocation::*;
            let mask = match flag {
                Negative => 0x80,
                Overflow => 0x40,
                Zero => 0x02,
                Carry => 0x01,
                _ => return None,
            };
            let w::Operand::Byte(bits) = i.operand else {
                return None;
            };
            (bits & mask != 0).then(|| u32::from(i.mnemonic == Sep))
        }
        (Xba, Register(Accumulator(Full))) => Some(u32::from((acc(Sixteen)? as u16).swap_bytes())),
        (Xba, Register(Accumulator(High))) => acc(Eight),
        (Xba, Register(Accumulator(Low))) => read(&Register(Accumulator(High)))
            .or_else(|| read(&Register(Accumulator(Full))).map(|n| n >> 8))
            .map(|n| n & 0xff),
        (Tax, Register(X(w))) | (Tay, Register(Y(w))) => acc(*w),
        (Txa, Register(Accumulator(_))) => index(X, widths.accumulator),
        (Tya, Register(Accumulator(_))) => index(Y, widths.accumulator),
        (Txy, Register(Y(w))) => index(X, *w),
        (Tyx, Register(X(w))) => index(Y, *w),
        (Tsx, Register(X(w))) => Some(read(&Register(StackPointer))? & mask(*w)),
        (Txs, Register(StackPointer)) => Some(stack(index(X, widths.index)?)),
        (Tcs, Register(StackPointer)) => Some(stack(acc(if mode == w::CpuMode::Emulation {
            Eight
        } else {
            Sixteen
        })?)),
        (Tsc, Register(Accumulator(Full))) => Some(stack(read(&Register(StackPointer))?)),
        (Tcd, Register(DirectPage)) => acc(Sixteen),
        (Tdc, Register(Accumulator(Full))) => Some(read(&Register(DirectPage))? & 0xffff),
        _ => None,
    }
}

fn input(at: &w::AnalysisPoint, l: &w::Location, n: u32) -> bool {
    use w::{Location::Register, RegisterLocation::*, Width::Eight};
    let Some(mode) = at.mode() else { return false };
    match l {
        // Block moves read both bytes even in M8. Accept only the
        // complete entry view so two seeds cannot disagree on a byte.
        Register(Accumulator(w::AccumulatorView::Full)) => n <= 0xffff,
        Register(DataBank) => n <= 0xff,
        Register(DirectPage) => n <= 0xffff,
        Register(StackPointer) if mode == w::CpuMode::Emulation => (0x100..=0x1ff).contains(&n),
        Register(StackPointer) => n <= 0xffff,
        Register(X(width) | Y(width)) if *width == mode.widths().index => {
            n <= if *width == Eight { 0xff } else { 0xffff }
        }
        _ => false,
    }
}

// Use the frame width already established by the profile. Emulation
// constrains the final S even on instructions whose transfer can cross
// the stack page midway through the operation (WDC §7.1).
fn stack_after(i: &w::Instruction, at: &w::AnalysisPoint, s: u32) -> Option<u32> {
    let mode = at.mode()?;
    let facts = w::semantics_at(i, at.location(), mode).ok()?;
    facts.location_accesses.iter().find_map(|access| {
        let w::Location::Memory(memory) = &access.location else {
            return None;
        };
        if !matches!(
            memory.address(),
            w::MemoryAddress::Stack | w::MemoryAddress::StackTransfer { .. }
        ) {
            return None;
        }
        let width = u32::from(memory.byte_len());
        let after = match access.kind {
            typed_isa_core::AccessKind::Read => s.wrapping_add(width),
            typed_isa_core::AccessKind::Write => s.wrapping_sub(width),
        };
        Some(if mode == w::CpuMode::Emulation {
            0x100 | (after & 0xff)
        } else {
            after & 0xffff
        })
    })
}

// WDC §§2.4 and 2.7. An M8 write leaves B intact. When X is set
// an eight-bit index has no analogous hidden byte.
fn overlap(
    mode: w::CpuMode,
    want: &w::Location,
    written: &w::Location,
    value: u32,
    read: impl Fn(&w::Location) -> Option<u32>,
) -> Option<u32> {
    use w::{
        AccumulatorView::{Full, High, Low},
        Location::Register,
        RegisterLocation::*,
        Width::{Eight, Sixteen},
    };
    let (Register(want), Register(written)) = (want, written) else {
        return None;
    };
    match (want, written) {
        (Accumulator(Low), Accumulator(Full)) | (X(Eight), X(Sixteen)) | (Y(Eight), Y(Sixteen)) => {
            Some(value & 0xff)
        }
        (Accumulator(High), Accumulator(Full)) | (XHigh, X(Sixteen)) | (YHigh, Y(Sixteen)) => {
            Some((value >> 8) & 0xff)
        }
        (Accumulator(Full), Accumulator(Low)) => {
            let b = read(&Register(Accumulator(High)))
                .or_else(|| Some(read(&Register(Accumulator(Full)))? >> 8))?;
            Some((b << 8) | (value & 0xff))
        }
        (X(Sixteen), X(Eight)) | (Y(Sixteen), Y(Eight)) if mode.widths().index == Eight => {
            Some(value & 0xff)
        }
        (X(Sixteen), XHigh) | (Y(Sixteen), YHigh) => {
            let low = if *written == XHigh {
                X(Eight)
            } else {
                Y(Eight)
            };
            let old = read(&Register(low)).or_else(|| read(&Register(*want)))?;
            Some((value << 8) | (old & 0xff))
        }
        _ => None,
    }
}

macro_rules! native {
    ($cpu:ty) => {
        impl RegisterProfile for $cpu {
            inline_encoding!();

            const RETAIN_INSTRUCTIONS: bool = true;

            fn tracks(l: &w::Location) -> bool {
                !matches!(l, w::Location::Memory(_))
            }
            fn accepts_input(at: &w::AnalysisPoint, l: &w::Location, n: u32) -> bool {
                input(at, l, n)
            }
            fn constant(
                i: &w::Instruction,
                at: &w::AnalysisPoint,
                l: &w::Location,
                read: impl Fn(&w::Location) -> Option<u32>,
            ) -> Option<u32> {
                use w::{
                    AddressingMode::Immediate, Location::Register, Mnemonic::*, Operand,
                    RegisterLocation::*, Width::Eight,
                };
                match (i.mnemonic, i.mode, l) {
                    (Lda | Ldx | Ldy, Immediate, Register(Accumulator(_) | X(_) | Y(_))) => {
                        match i.operand {
                            Operand::Byte(n) => Some(u32::from(n)),
                            Operand::Word(n) => Some(u32::from(n)),
                            _ => None,
                        }
                    }
                    (Inx | Iny | Dex | Dey, _, Register(X(width) | Y(width))) => {
                        let mask = if *width == Eight { 0xff } else { 0xffff };
                        let step = if matches!(i.mnemonic, Inx | Iny) {
                            1
                        } else {
                            -1
                        };
                        let old = read(l).or_else(|| match l {
                            Register(X(Eight)) => read(&Register(X(w::Width::Sixteen))),
                            Register(Y(Eight)) => read(&Register(Y(w::Width::Sixteen))),
                            _ => None,
                        })?;
                        Some(old.wrapping_add_signed(step) & mask)
                    }
                    (Sep, w::AddressingMode::ImmediateByte, Register(XHigh | YHigh)) => Some(0),
                    (Mvn | Mvp, _, Register(DataBank)) => match i.operand {
                        Operand::BlockMove {
                            destination_bank, ..
                        } => Some(u32::from(destination_bank)),
                        _ => None,
                    },
                    (op, _, Register(StackPointer)) if !matches!(op, Tcs | Txs) => {
                        stack_after(i, at, read(l)?)
                    }
                    _ => transfer(i, at.mode()?, l, read),
                }
            }
            fn overlapping_constant(
                i: &w::Instruction,
                at: &w::AnalysisPoint,
                l: &w::Location,
                written: &w::Location,
                read: impl Fn(&w::Location) -> Option<u32>,
            ) -> Option<u32> {
                let value = Self::constant(i, at, written, &read)?;
                overlap(at.mode()?, l, written, value, read)
            }
            fn combined_constant(
                i: &w::Instruction,
                at: &w::AnalysisPoint,
                l: &w::Location,
                read: impl Fn(&w::Location) -> Option<u32>,
            ) -> Option<u32> {
                if i.mnemonic != w::Mnemonic::Xba {
                    return None;
                }
                transfer(i, at.mode()?, l, read)
            }
        }
    };
}
native!(w::W65C816M8X8);
native!(w::W65C816M8X16);
native!(w::W65C816M16X8);
native!(w::W65C816M16X16);
