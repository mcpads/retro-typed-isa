use super::*;
use v30 as v;
use w65c816 as w;

/// V30 native register state. CS:IP and SP are recorded in [Sample].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct V30Registers {
    /// AX, CX, DX, BX, BP, SI and DI, in this order.
    pub general: [u16; 7],
    /// SS, DS and ES, in this order.
    pub segments: [u16; 3],
    /// Raw FLAGS including IF.
    pub flags: u16,
}

impl TraceProfile for v::V30 {
    type Word = u16;
    type Registers = V30Registers;
    fn valid_boundary(
        entry: &Sample<Self>,
        sample: &Sample<Self>,
        target: Option<&v::CodeLocation>,
    ) -> bool {
        // The admitted comparisons may only write the six arithmetic flags.
        target.is_none() && (entry.registers.flags ^ sample.registers.flags) & !0x08d5 == 0
    }
    fn values(entry: &v::AnalysisPoint, r: &V30Registers) -> Option<Vec<(v::Location, u16)>> {
        use v::{Location::*, Register16 as R, SegmentRegister as G};
        if (r.flags & 0x200 != 0) != (entry.interrupt_state == v::InterruptState::Enabled) {
            return None;
        }
        let regs = [R::AX, R::CX, R::DX, R::BX, R::BP, R::SI, R::DI]
            .into_iter()
            .map(Register16)
            .zip(r.general);
        let segments = [G::SS, G::DS, G::ES]
            .into_iter()
            .map(SegmentRegister)
            .zip(r.segments);
        let flags = [
            (0, v::Flag::Carry),
            (2, v::Flag::Parity),
            (4, v::Flag::AuxiliaryCarry),
            (6, v::Flag::Zero),
            (7, v::Flag::Sign),
            (11, v::Flag::Overflow),
        ]
        .into_iter()
        .map(|(shift, flag)| (Flag(flag), (r.flags >> shift) & 1));
        Some(regs.chain(segments).chain(flags).collect())
    }
    fn stack_byte(entry: &Sample<Self>, depth: usize) -> Option<v::CodeLocation> {
        Some(v::CodeLocation {
            seg: entry.registers.segments[0],
            off: entry
                .sp
                .checked_sub(u16::try_from(depth).ok()?.checked_add(1)?)?,
        })
    }
    fn data_matches(
        ins: &v::Instruction,
        before: &V30Registers,
        after: &V30Registers,
        bytes: &[u8],
    ) -> bool {
        use v::{Instruction::Mov, Operand::*, Register16 as R};
        let (r, state) = match ins {
            Mov {
                dest: Mem(_),
                src: Imm16(value),
            } => return value.to_le_bytes() == bytes,
            Mov {
                dest: Reg16(r),
                src: Mem(_),
            } => (r, after),
            Mov {
                dest: Mem(_),
                src: Reg16(r),
            } => (r, before),
            _ => return false,
        };
        [R::AX, R::CX, R::DX, R::BX, R::BP, R::SI, R::DI]
            .iter()
            .position(|reg| reg == r)
            .is_some_and(|i| state.general[i].to_le_bytes() == bytes)
    }
    fn frame(continuation: &v::CodeLocation) -> Vec<u8> {
        continuation.off.to_le_bytes().to_vec()
    }
}

/// Native W65C816 state. PBR:PC and S are recorded in [Sample].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeRegisters {
    /// Full accumulator including B even for M=1.
    pub c: u16,
    /// Full X.
    pub x: u16,
    /// Full Y.
    pub y: u16,
    /// Direct page.
    pub d: u16,
    /// Data bank.
    pub dbr: u8,
    /// Processor status.
    pub p: u8,
    /// Observed emulation bit.
    pub e: bool,
}

fn native(entry: &w::AnalysisPoint, r: &NativeRegisters) -> Option<Vec<(w::Location, u16)>> {
    use w::{
        AccumulatorView::*, Location::*, RegisterLocation::*, StatusLocation::*, Width::Eight,
    };
    let w::CpuMode::Native(widths) = entry.mode()? else {
        return None;
    };
    if r.e
        || (r.p & 0x20 != 0) != (widths.accumulator == Eight)
        || (r.p & 0x10 != 0) != (widths.index == Eight)
        || (widths.index == Eight && (r.x > 255 || r.y > 255))
    {
        return None;
    }
    let mut values = vec![
        (Register(X(widths.index)), r.x),
        (Register(Y(widths.index)), r.y),
        (Register(DirectPage), r.d),
        (Register(DataBank), r.dbr.into()),
    ];
    if widths.accumulator == Eight {
        values.push((Register(Accumulator(Low)), r.c & 255));
        values.push((Register(Accumulator(High)), r.c >> 8));
    } else {
        values.push((Register(Accumulator(Full)), r.c));
    }
    for (bit, flag) in [
        Carry,
        Zero,
        InterruptDisable,
        Decimal,
        IndexWidth,
        AccumulatorWidth,
        Overflow,
        Negative,
    ]
    .into_iter()
    .enumerate()
    {
        values.push((Status(flag), ((r.p >> bit) & 1).into()));
    }
    Some(values)
}

macro_rules! native_profile {
    ($cpu:ty) => {
        impl TraceProfile for $cpu {
            type Word = u16;
            type Registers = NativeRegisters;
            fn values(
                entry: &w::AnalysisPoint,
                r: &NativeRegisters,
            ) -> Option<Vec<(w::Location, u16)>> {
                native(entry, r)
            }
            fn stack_byte(entry: &Sample<Self>, depth: usize) -> Option<w::CodeLocation> {
                Some(w::CodeLocation::new(
                    0,
                    entry.sp.checked_sub(depth.try_into().ok()?)?,
                ))
            }
            fn data_matches(
                ins: &w::Instruction,
                before: &NativeRegisters,
                after: &NativeRegisters,
                bytes: &[u8],
            ) -> bool {
                let word = match ins.mnemonic {
                    w::Mnemonic::Lda => after.c,
                    w::Mnemonic::Sta => before.c,
                    _ => return false,
                };
                let width = if before.p & 0x20 != 0 { 1 } else { 2 };
                word.to_le_bytes()[..width] == *bytes
            }
            fn frame(continuation: &w::CodeLocation) -> Vec<u8> {
                let [lo, hi] = continuation.program_counter().wrapping_sub(1).to_le_bytes();
                vec![lo, hi, continuation.bank()]
            }
        }
    };
}
native_profile!(w::W65C816M8X8);
native_profile!(w::W65C816M8X16);
native_profile!(w::W65C816M16X8);
native_profile!(w::W65C816M16X16);
