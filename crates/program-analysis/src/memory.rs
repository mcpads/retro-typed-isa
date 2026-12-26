//! Resolve placed data operands in one logical CPU address space.
//! All effects come from the reachable graph, before register updates.
//! No device state is read and no execution is simulated.
//!
//! Use [Image::prepare] to share one inventory across entry checks.
//! [PreparedImage::check_output] compares a supplied snapshot using a
//! caller-defined file mapping. [PreparedImage::map_storage] adds write
//! protection across explicit storage aliases. Check each declared start
//! with [PreparedImage::verify_entries] or [MappedImage::verify_entries].

use crate::{ByteSpan, RegisterAnalysis, RegisterProfile, alignment::Error};
#[cfg(feature = "sm83")]
use typed_isa_core::AccessKind;
use typed_isa_core::LocationAccess;

#[cfg(feature = "arm7tdmi")]
mod arm;
#[cfg(feature = "arm7tdmi")]
pub use arm::arm7;
#[cfg(feature = "arm946e-s")]
pub use arm::arm946;
mod cases;
pub use cases::MemoryCases;
mod image;
#[cfg(feature = "m68000")]
mod m68000;
mod policy;
#[cfg(feature = "rp2a03")]
mod rp2a03;
#[cfg(feature = "w65c816")]
mod w65c816;
#[cfg(feature = "z80")]
mod z80;
pub(super) use image::validate_image;
pub use image::{
    AllowedExit, CompletionError, EntryErrors, EntryReport, ExitSite, Image, ImageAddress,
    ImageContract, ImageEntry, ImageError, ImagePart, ImageRegion, MappedError, MappedImage,
    OutputError, PreparedImage, StorageError, StorageTarget, StorageWindow,
};
pub use policy::{Policy, Reason, StridedViolation, Violation};

/// One contiguous portion of an architectural memory access. A wrapped
/// access produces two portions with the same source. An unresolved
/// operand remains in the result, even if its pointer read is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Operand<'a, L> {
    /// Original location, direction and occurrence in the instruction facts.
    pub source: &'a LocationAccess<L>,
    /// Exact inclusive bytes or the reason they could not be established.
    pub bytes: Result<ByteSpan, Error>,
}

/// A profile that can enumerate every memory operand, including unknowns.
pub trait MemoryProfile: RegisterProfile {
    /// Resolve an instruction in graph order. Return None only for an
    /// absent index. Preserve repeated, conditional and implicit accesses.
    fn operands(
        analysis: &RegisterAnalysis<Self>,
        index: usize,
    ) -> Option<Vec<Operand<'_, Self::Location>>> {
        Self::operands_with(analysis, index, |l| {
            let j = analysis.locations.iter().position(|r| r == l)?;
            analysis.before.get(index)?.get(j)?.value.constant
        })
    }

    /// As [Self::operands], with a specific assignment of incoming values.
    /// Resolve every operand from the supplied reader. The default declines
    /// refinement for profiles that only implement the single-address query.
    fn operands_with<'a>(
        _analysis: &'a RegisterAnalysis<Self>,
        _index: usize,
        _read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, Self::Location>>> {
        None
    }
}

impl<S: MemoryProfile> RegisterAnalysis<S> {
    /// Data accesses at a reachable graph index. No operands yields an
    /// empty vector. An invalid index yields None. A known pointer location
    /// does not establish its contents.
    pub fn memory_operands(&self, index: usize) -> Option<Vec<Operand<'_, S::Location>>> {
        S::operands(self, index)
    }
}

#[cfg(any(
    feature = "allegrex",
    feature = "arm7tdmi",
    feature = "psx-r3000a",
    feature = "rp2a03",
    feature = "sm83",
    feature = "w65c816",
    feature = "z80"
))]
type Parts = (ByteSpan, Option<ByteSpan>);

#[cfg(any(feature = "rp2a03", feature = "sm83", feature = "z80"))]
fn byte(n: u32) -> ByteSpan {
    ByteSpan::new(n, 1).expect("one byte")
}

#[cfg(feature = "sm83")]
impl MemoryProfile for sm83::Sm83 {
    fn operands_with<'a>(
        a: &'a RegisterAnalysis<Self>,
        index: usize,
        read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, Self::Location>>> {
        use sm83::{Location::Memory, MemoryAddress, Register16};
        let item = a.graph.facts().instructions().get(index)?;
        let mut stack_offset = 0;
        Some(collect(&item.semantics.location_accesses, |access| {
            let Memory(address) = access.location else {
                return None;
            };
            let resolved = if address == MemoryAddress::Stack {
                // RGBDS gbz80(7): PUSH decrements before writing,
                // POP increments after reading.
                let offset = stack_offset;
                stack_offset += 1;
                crate::profiles::sm83::pair_value(Register16::Sp, read).map(|sp| {
                    match access.kind {
                        AccessKind::Read => sp.wrapping_add(offset),
                        AccessKind::Write => sp.wrapping_sub(offset + 1),
                    }
                })
            } else {
                crate::profiles::sm83::address(address, read)
            };
            Some(
                resolved
                    .map(|n| (byte(n.into()), None))
                    .ok_or(Error::Unresolved),
            )
        }))
    }
}

#[cfg(feature = "allegrex")]
impl MemoryProfile for allegrex::Allegrex {
    fn operands_with<'a>(
        a: &'a RegisterAnalysis<Self>,
        index: usize,
        read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, Self::Location>>> {
        use allegrex::{GeneralRegister as R, ImplicitState, Location::*, MemoryWidth, Reference};
        let item = a.graph.facts().instructions().get(index)?;
        Some(collect(&item.semantics.location_accesses, |access| {
            let m = match access.location {
                Memory(m) => m,
                Implicit(ImplicitState::Cache(_)) => return Some(Err(Error::Unsupported)),
                _ => return None,
            };
            let base = m.address.base;
            let value = if base == R::ZERO {
                Some(0)
            } else {
                read(&GeneralRegister(base))
            };
            let bytes = value.ok_or(Error::Unresolved).and_then(|value| {
                // The profile selects bytes for LWL/LWR and whole words for
                // SVL.Q/SVR.Q. A merge does not require block alignment.
                let Some(Reference::Memory { address, byte_len }) = m.resolve(value) else {
                    return Err(Error::Unsupported);
                };
                let alignment = match m.width {
                    MemoryWidth::Known(n) => u32::from(n),
                    MemoryWidth::Merge(_) => 1,
                };
                crate::alignment::check(address, u32::from(byte_len), alignment)
            });
            Some(bytes.map(|span| (span, None)))
        }))
    }
}

#[cfg(feature = "psx-r3000a")]
impl MemoryProfile for psx_r3000a::PsxR3000A {
    fn operands_with<'a>(
        a: &'a RegisterAnalysis<Self>,
        index: usize,
        read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, Self::Location>>> {
        use psx_r3000a::Location::{Gpr, Memory};
        let item = a.graph.facts().instructions().get(index)?;
        Some(collect(&item.semantics.location_accesses, |access| {
            let Memory(m) = access.location else {
                return None;
            };
            let span = crate::alignment::psx_span(m, |r| read(&Gpr(r)));
            Some(span.map(|bytes| (bytes, None)))
        }))
    }
}

#[cfg(any(
    feature = "allegrex",
    feature = "arm7tdmi",
    feature = "psx-r3000a",
    feature = "rp2a03",
    feature = "sm83",
    feature = "w65c816",
    feature = "z80"
))]
fn collect<L>(
    accesses: &[LocationAccess<L>],
    mut resolve: impl FnMut(&LocationAccess<L>) -> Option<Result<Parts, Error>>,
) -> Vec<Operand<'_, L>> {
    let mut result = Vec::new();
    for source in accesses {
        let Some(parts) = resolve(source) else {
            continue;
        };
        result.push(Operand {
            source,
            bytes: parts.map(|(first, _)| first),
        });
        if let Ok((_, Some(rest))) = parts {
            result.push(Operand {
                source,
                bytes: Ok(rest),
            });
        }
    }
    result
}
