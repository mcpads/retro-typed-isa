//! Check the alignment of known data accesses. Code placement, reachability,
//! read permissions and the address space mapping are independent obligations.
//!
//! Layout checks accept explicit byte widths and alignment requirements.
//! The ARM adapter checks a scalar operand against caller-specified alignment.
//! The SuperH, MC68000 and PSX adapters derive requirements from the placed
//! instruction for supported data operands. They do not predict exceptions.

use crate::ByteSpan;
#[cfg(any(feature = "sh2-core", feature = "sh4-core"))]
use crate::superh;
use std::ops::RangeInclusive;
use typed_isa_core::AccessKind;
#[cfg(any(
    feature = "psx-r3000a-core",
    feature = "sh2-core",
    feature = "sh4-core"
))]
use typed_isa_core::StaticSemantics;
#[cfg(any(feature = "psx-r3000a-core", feature = "sh2-core"))]
use typed_isa_core::TypedIsa;

#[cfg(feature = "arm7tdmi")]
pub(crate) mod arm;
#[cfg(feature = "m68000-core")]
pub(crate) mod mc68000;
#[cfg(feature = "arm7tdmi")]
pub use arm::verify_arm_offset;
#[cfg(feature = "m68000-core")]
pub use mc68000::verify_m68000;

/// Failure to prove a requested data access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// Empty index range, zero width or stride, or non-power-of-two alignment.
    #[error("invalid access layout")]
    InvalidLayout,
    /// An address calculation or the final byte leaves the 32-bit space.
    #[error("data address overflow")]
    Overflow,
    /// The first selected address that fails the requirement.
    #[error("data address {address:#010x} requires {alignment}-byte alignment")]
    Misaligned {
        /// Effective address of the offending access.
        address: u32,
        /// Required alignment in bytes.
        alignment: u32,
    },
    /// Invalid placement, instruction, or decode state.
    #[error("invalid placed instruction or profile state")]
    Instruction,
    /// The instruction does not access memory.
    #[error("expected a memory operand")]
    NoMemory,
    /// The instruction is outside the ordinary data access policy.
    #[error("unsupported memory access")]
    Unsupported,
    /// A required register value or physical bank was not established.
    #[error("unresolved address input")]
    Unresolved,
}

/// Check one nonempty access. Supply the actual alignment requirement,
/// which can differ from the number of bytes transferred.
pub fn check(address: u32, byte_len: u32, alignment: u32) -> Result<ByteSpan, Error> {
    check_indexed(address, 0..=0, 1, byte_len, alignment)
}

/// Check every start in `base + index * stride` in constant time. The
/// returned extent includes any gaps. No intermediate or final byte may
/// wrap. A nonempty singleton does not constrain the stride's alignment.
pub fn check_indexed(
    base: u32,
    indices: RangeInclusive<u32>,
    stride: u32,
    byte_len: u32,
    alignment: u32,
) -> Result<ByteSpan, Error> {
    if indices.is_empty() || stride == 0 || byte_len == 0 || !alignment.is_power_of_two() {
        return Err(Error::InvalidLayout);
    }
    let multiple = indices.start() != indices.end();
    let bytes = ByteSpan::indexed(base, indices, stride, byte_len).ok_or(Error::Overflow)?;
    if !bytes.first().is_multiple_of(alignment) {
        return Err(Error::Misaligned {
            address: bytes.first(),
            alignment,
        });
    }
    if multiple && !stride.is_multiple_of(alignment) {
        // ByteSpan::indexed already proved that the second start exists.
        return Err(Error::Misaligned {
            address: bytes.first() + stride,
            alignment,
        });
    }
    Ok(bytes)
}

/// One checked operand. Read-modify-write reports both directions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Access {
    /// Architectural direction of the operand.
    pub kind: AccessKind,
    /// Exact bytes accessed, including the last byte.
    pub bytes: ByteSpan,
}

/// Check a placed PSX data operand with the base register value visible
/// to this instruction. Ordinary halfwords and words require natural
/// alignment. LWL, LWR, SWL and SWR select lanes of a single word.
/// See [PSX-SPX](https://psx-spx.consoledev.net/cpuspecifications/#unaligned-loadstore-details).
#[cfg(feature = "psx-r3000a-core")]
pub fn verify_psx(
    op: &psx_r3000a::Instruction,
    pc: u32,
    read: impl Fn(psx_r3000a::Register) -> Option<u32>,
) -> Result<Access, Error> {
    use psx_r3000a::{Location, PsxR3000A};
    PsxR3000A::encode_one(op, &pc).map_err(|_| Error::Instruction)?;
    let facts = PsxR3000A::semantics(op, &pc).map_err(|_| Error::Instruction)?;
    let mut operands = facts.location_accesses.iter().filter_map(|access| {
        let Location::Memory(m) = access.location else {
            return None;
        };
        Some((access.kind, m))
    });
    let (kind, memory) = operands.next().ok_or(Error::NoMemory)?;
    if operands.next().is_some() {
        return Err(Error::Unsupported);
    }
    Ok(Access {
        kind,
        bytes: psx_span(memory, read)?,
    })
}

#[cfg(feature = "psx-r3000a-core")]
pub(crate) fn psx_span(
    memory: psx_r3000a::MemoryLocation,
    read: impl Fn(psx_r3000a::Register) -> Option<u32>,
) -> Result<ByteSpan, Error> {
    let base = if memory.base == psx_r3000a::Register::ZERO {
        0
    } else {
        read(memory.base).ok_or(Error::Unresolved)?
    };
    let transfer = memory.resolve(base);
    let alignment = if memory.merge.is_some() {
        1
    } else {
        u32::from(memory.byte_len)
    };
    check(transfer.address, u32::from(transfer.byte_len), alignment)
}

/// Check an ordinary SH-2 data instruction using exact values *before* it.
/// Exception frames are excluded. A PC-relative access must have its
/// ordinary PC base. The caller must establish the legality of any slot.
/// See the SH-2 SH7047 hardware manual, Address Error Sources.
#[cfg(feature = "sh2-core")]
pub fn verify_sh2(
    op: &sh2::Instruction,
    pc: u32,
    read: impl Fn(sh2::Location) -> Option<u32>,
) -> Result<Vec<Access>, Error> {
    use sh2::Sh2;
    Sh2::encode_one(op, &pc).map_err(|_| Error::Instruction)?;
    let facts = Sh2::semantics(op, &pc).map_err(|_| Error::Instruction)?;
    checked(superh::sh2_operands(pc, &facts.location_accesses, read))
}

/// Check ordinary SH-4 data accesses at an explicit PR/SZ and bank context.
/// Supply pre-instruction register values. Unknown address banks and cache
/// operations (including the purge in TAS.B) are rejected. As for
/// `verify_sh2`, establish any slot context
/// separately. See SH-4 Software Manual §§2.5, 5 (Data Address Error), 9.
#[cfg(feature = "sh4-core")]
pub fn verify_sh4<P>(
    op: &sh4::Instruction,
    at: sh4::AnalysisPoint,
    read: impl Fn(sh4::Location) -> Option<u32>,
) -> Result<Vec<Access>, Error>
where
    P: sh4::Sh4Profile<CodeLocation = u32>
        + StaticSemantics<AnalysisPoint = sh4::AnalysisPoint, Location = sh4::Location>,
{
    P::encode_one(op, &at.location).map_err(|_| Error::Instruction)?;
    let facts = P::semantics(op, &at).map_err(|_| Error::Instruction)?;
    checked(superh::sh4_operands(at, &facts.location_accesses, read))
}

#[cfg(any(feature = "sh2-core", feature = "sh4-core"))]
fn checked<'a, L: 'a>(
    operands: impl Iterator<Item = crate::memory::Operand<'a, L>>,
) -> Result<Vec<Access>, Error> {
    let accesses = operands
        .map(|op| {
            Ok(Access {
                kind: op.source.kind,
                bytes: op.bytes?,
            })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    if accesses.is_empty() {
        Err(Error::NoMemory)
    } else {
        Ok(accesses)
    }
}
