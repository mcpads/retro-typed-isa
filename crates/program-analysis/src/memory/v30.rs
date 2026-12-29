//! NEC V20/V30 User's Manual §§10–11, V30MZ Hardware Preliminary
//! §§3.4–3.5. Keep the segmented PC in the graph. Compare code and
//! data in the same 20-bit bus space only when checking byte ranges.
use super::{Error, ImageAddress, MemoryProfile, Operand, Parts, collect};
use crate::{
    ByteSpan, RegisterAnalysis,
    profiles::v30::{byte, effective, word},
};
use ::v30::{
    CodeLocation, Instruction as I, Location as L, MemoryLocation, OffsetAddress as O,
    Register8 as B, Register16 as W, SegmentSelection as S, V30,
};
use typed_isa_core::LocationAccess;

const BUS_SIZE: u32 = 1 << 20;

fn bus(at: CodeLocation) -> u32 {
    at.linear() & (BUS_SIZE - 1)
}

impl ImageAddress for CodeLocation {
    fn instruction_bytes(&self, width: u32) -> Option<ByteSpan> {
        // ImageAddress promises a single contiguous span. A new encoding
        // cannot extend past either the end of the segment or the bus.
        self.off.instruction_bytes(width)?;
        let span = ByteSpan::new(bus(*self), width)?;
        (span.last() < BUS_SIZE).then_some(span)
    }
}

impl MemoryProfile for V30 {
    fn operands_with<'a>(
        analysis: &'a RegisterAnalysis<Self>,
        index: usize,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, L>>> {
        let item = analysis.graph().facts().instructions().get(index)?;
        let instruction = analysis.retained_instruction(index)?;
        Some(operands(
            &item.semantics.location_accesses,
            instruction,
            true,
            read,
        ))
    }
}

#[cfg(feature = "v30mz")]
impl MemoryProfile for v30mz::V30Mz {
    fn operands_with<'a>(
        analysis: &'a RegisterAnalysis<Self>,
        index: usize,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, L>>> {
        let item = analysis.graph().facts().instructions().get(index)?;
        let instruction = analysis.retained_instruction(index)?.as_v_series();
        Some(operands(
            &item.semantics.location_accesses,
            instruction,
            false,
            read,
        ))
    }
}

fn operands<'a>(
    accesses: &'a [LocationAccess<L>],
    mut ins: &I,
    native_v30: bool,
    read: impl Fn(&L) -> Option<u32> + Copy,
) -> Vec<Operand<'a, L>> {
    // The profile already resolved segment overrides and the direction
    // and occurrence of every implicit operand. Repetitions and packed
    // decimal strings describe a single element of a longer transfer.
    while let I::SegmentOverride {
        instruction: inner, ..
    }
    | I::BusLock(inner) = ins
    {
        ins = inner;
    }
    let stream = matches!(
        ins,
        I::Rep(_) | I::Repne(_) | I::Repc(_) | I::Repnc(_) | I::Add4s | I::Sub4s | I::Cmp4s
    );
    let wraps = native_v30 && wraps_word(ins);
    collect(accesses, |source| match source.location {
        L::Port { .. } | L::ExternalProcessorCommand { .. } => Some(Err(Error::Unsupported)),
        L::Memory(_) if stream => Some(Err(Error::Unsupported)),
        L::Memory(location) => Some(resolve(location, wraps, read)),
        _ => None,
    })
}

// SingleStepTests/v30 2ba1d259, v1/full/core/{89,8B,58}.MOO.gz.
// These native V30 word transfers read or write the high byte at
// offset zero. MOV via direct AX moffs has a different encoding.
fn wraps_word(ins: &I) -> bool {
    use ::v30::{
        EffectiveAddressBase::Direct,
        Operand::{Mem, Reg16},
    };
    match ins {
        I::Mov {
            dest: Mem(m),
            src: Reg16(r),
        }
        | I::Mov {
            dest: Reg16(r),
            src: Mem(m),
        } => *r != W::AX || m.base() != Direct,
        I::Pop { dest: Reg16(_) } => true,
        _ => false,
    }
}

fn resolve(
    location: MemoryLocation,
    wraps: bool,
    read: impl Fn(&L) -> Option<u32> + Copy,
) -> Result<Parts, Error> {
    let reg = |r| word(r, read);
    let off = match location.offset {
        O::Direct(n) => Some(n),
        O::Effective { base, displacement } => effective(base, displacement, read),
        O::Register(r) => reg(r),
        O::Stack => reg(W::SP),
        O::StackRelative(delta) => reg(W::SP).map(|sp| sp.wrapping_add_signed(delta)),
        O::Xlat => {
            let al = byte(B::AL, read).ok_or(Error::Unresolved)?;
            reg(W::BX).map(|base| base.wrapping_add(u16::from(al)))
        }
    }
    .ok_or(Error::Unresolved)?;
    let seg = match location.segment {
        S::CurrentCode(s) => s,
        S::Zero => 0,
        S::Register(r) => read(&L::SegmentRegister(r))
            .and_then(|n| u16::try_from(n).ok())
            .ok_or(Error::Unresolved)?,
    };
    parts(CodeLocation { seg, off }, location.byte_len, wraps)
}

pub(super) fn parts(at: CodeLocation, width: u8, wraps: bool) -> Result<Parts, Error> {
    let first = bus(at);
    let len = u32::from(width);
    if u32::from(at.off) + len > 1 << 16 {
        if !wraps || width != 2 {
            return Err(Error::Unsupported);
        }
        let high = bus(CodeLocation {
            seg: at.seg,
            off: 0,
        });
        return Ok((ByteSpan::new(first, 1).unwrap(), ByteSpan::new(high, 1)));
    }
    // The offset can fit in sixteen bits even when the physical bus
    // wraps. In that case the second portion starts at physical zero.
    let head = len.min(BUS_SIZE - first);
    Ok((
        ByteSpan::new(first, head).ok_or(Error::Unsupported)?,
        ByteSpan::new(0, len - head),
    ))
}

#[cfg(kani)]
mod proofs;
