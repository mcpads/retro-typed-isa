//! Resolve the profile's ordered memory effects before the register writes.
//! Keep I/O, descriptor, repeated and external effects visible on failure.
use super::Segments;
use crate::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{MemoryProfile, Operand},
    profiles::i386::{effective, pointer, register, truncate},
};
use ::i386::{
    AddressSize, AnalysisPoint, EffectiveAddress, GeneralRegister as G, I386Profile, Instruction,
    Location as L, MemoryExtent, MemoryLocation, MemoryWidth as Width, OffsetAddress as Offset,
    Operation as Op, Prefix, Register8 as B, Register32 as D, SegmentRegister as SR,
    SegmentSelection,
};
use typed_isa_core::AccessKind;

pub(super) fn inventory<'a, S>(
    analysis: &'a RegisterAnalysis<S>,
    index: usize,
    segments: Option<&Segments>,
    read: impl Fn(&L) -> Option<u32> + Copy,
) -> Option<Vec<Operand<'a, L>>>
where
    S: I386Profile + MemoryProfile<Location = L, AnalysisPoint = AnalysisPoint>,
{
    let item = analysis.graph().facts().instructions().get(index)?;
    let instruction = analysis.retained_instruction(index)?;
    let mut result = Vec::new();
    for source in &item.semantics.location_accesses {
        let bytes = match source.location {
            L::Memory(m) => resolve(segments, instruction, m, read),
            L::Port { .. }
            | L::ControlRegister(_)
            | L::DebugRegister(_)
            | L::TestRegister(_)
            | L::Implicit(_) => Err(Error::Unsupported),
            L::SegmentRegister(_) if source.kind == AccessKind::Write => Err(Error::Unsupported),
            L::GeneralRegister(_)
            | L::SegmentRegister(_)
            | L::Flag(_)
            | L::IoPrivilegeLevel
            | L::Flags => continue,
        };
        result.push(Operand { source, bytes });
    }
    Some(result)
}

fn extent(m: MemoryExtent) -> Result<u32, Error> {
    use MemoryExtent::{KnownBytes, Operand};
    Ok(match m {
        KnownBytes(0) => return Err(Error::Unsupported),
        KnownBytes(n) => n.into(),
        Operand(Width::Byte) => 1,
        Operand(Width::Word) => 2,
        Operand(Width::Doubleword | Width::BoundPairWord | Width::FarPointerWord) => 4,
        Operand(Width::FarPointerDoubleword) => 6,
        Operand(Width::BoundPairDoubleword) => 8,
        Operand(Width::PseudoDescriptor | Width::Address | Width::Coprocessor) => {
            return Err(Error::Unsupported);
        }
    })
}

fn resolve(
    segments: Option<&Segments>,
    ins: &Instruction,
    memory: MemoryLocation,
    read: impl Fn(&L) -> Option<u32> + Copy,
) -> Result<ByteSpan, Error> {
    if ins
        .prefixes()
        .as_slice()
        .iter()
        .any(|p| matches!(p, Prefix::Repeat | Prefix::RepeatNotEqual))
        || matches!(
            ins.operation(),
            Op::Descriptor(_) | Op::CoprocessorEscape(_)
        )
    {
        return Err(Error::Unsupported);
    }
    // A POP memory destination using ESP cannot use the incoming ESP
    // directly. Do not substitute the stack read's address calculation.
    if matches!(ins.operation(), Op::Pop)
        && matches!(
            memory.offset,
            Offset::Effective(EffectiveAddress::Bits32 {
                base: Some(D::Esp),
                ..
            })
        )
    {
        return Err(Error::Unsupported);
    }
    let width = extent(memory.extent)?;
    let map = segments.ok_or(Error::Unresolved)?;
    let segment = match memory.segment {
        SegmentSelection::CurrentCode(selector) if selector != map.cs_selector => {
            return Err(Error::Instruction);
        }
        SegmentSelection::CurrentCode(_) | SegmentSelection::Register(SR::Cs) => map.cs,
        SegmentSelection::Register(SR::Ds) => map.ds,
        SegmentSelection::Register(SR::Es) => map.es,
        SegmentSelection::Register(SR::Ss) => map.ss,
        SegmentSelection::Register(SR::Fs) => map.fs,
        SegmentSelection::Register(SR::Gs) => map.gs,
    };
    let reg = |r| register(r, read).ok_or(Error::Unresolved);
    let addr = |ea| effective(ea, read).ok_or(Error::Unresolved);
    let offset = match memory.offset {
        Offset::Effective(ea) => addr(ea)?,
        Offset::Stack(size) => reg(pointer(size, D::Esp))?,
        Offset::StackRelative { size, displacement } => {
            let sp = reg(pointer(size, D::Esp))?;
            truncate(size, sp.wrapping_add_signed(i32::from(displacement)))
        }
        Offset::StringSource(size) => reg(pointer(size, D::Esi))?,
        Offset::StringDestination(size) => reg(pointer(size, D::Edi))?,
        Offset::Translate | Offset::Translate32 => {
            let size = if memory.offset == Offset::Translate {
                AddressSize::Bits16
            } else {
                AddressSize::Bits32
            };
            let base = reg(pointer(size, D::Ebx))?;
            truncate(size, base.wrapping_add(reg(G::Byte(B::Al))?))
        }
        Offset::BitString { base, index } => {
            let bit = match (width, index) {
                (2, G::Word(_)) => i32::from(reg(index)? as i16),
                (4, G::Doubleword(_)) => reg(index)? as i32,
                _ => return Err(Error::Unsupported),
            };
            let delta = bit.div_euclid(8 * width as i32) * width as i32;
            truncate(base.address_size(), addr(base)?.wrapping_add_signed(delta))
        }
    };
    // A series of SP/BP-relative accesses cannot be represented as one
    // contiguous interval if a 16-bit pointer crosses its boundary.
    if matches!(ins.operation(), Op::Enter | Op::PushAll | Op::PopAll)
        && matches!(
            memory.offset,
            Offset::Stack(AddressSize::Bits16)
                | Offset::StackRelative {
                    size: AddressSize::Bits16,
                    ..
                }
                | Offset::Effective(EffectiveAddress::Bits16 { .. })
        )
        && offset + width > (1 << 16)
    {
        return Err(Error::Overflow);
    }
    segment.bytes(offset, width)
}
