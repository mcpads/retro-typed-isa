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
    type Registers = V30Registers;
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
        Some(regs.chain(segments).chain([(Flags, r.flags)]).collect())
    }
    fn frame(continuation: &v::CodeLocation) -> Vec<u8> {
        continuation.off.to_le_bytes().to_vec()
    }
    fn spans(program: &Self::Program) -> &[Span<Self>] {
        program.instruction_spans()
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
            type Registers = NativeRegisters;
            fn values(
                entry: &w::AnalysisPoint,
                r: &NativeRegisters,
            ) -> Option<Vec<(w::Location, u16)>> {
                native(entry, r)
            }
            fn frame(continuation: &w::CodeLocation) -> Vec<u8> {
                let [lo, hi] = continuation.program_counter().wrapping_sub(1).to_le_bytes();
                vec![lo, hi, continuation.bank()]
            }
            fn spans(program: &Self::Program) -> &[Span<Self>] {
                program.instruction_spans()
            }
        }
    };
}
native_profile!(w::W65C816M8X8);
native_profile!(w::W65C816M8X16);
native_profile!(w::W65C816M16X8);
native_profile!(w::W65C816M16X16);
