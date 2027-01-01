//! Check PSX, SuperH and MC68000 tables and Z80 routes without adding
//! edges to ordinary control flow. Supply typed code and immutable bytes
//! separately. Closed dispatch checks also verify the selected functions.

#[cfg(any(feature = "psx-r3000a", feature = "sh2", feature = "sh4"))]
pub use crate::calls::arms::{Arm, ArmContract, ArmError, VerifiedArms};

#[cfg(feature = "sh2")]
mod choice;
#[cfg(feature = "m68000")]
mod mc68000;
#[cfg(feature = "psx-r3000a")]
mod paths;
#[cfg(any(feature = "sh2", feature = "sh4"))]
mod superh;
#[cfg(any(feature = "sh2", feature = "sh4"))]
pub use superh::{SuperhCalls, SuperhError, SuperhPrefix, SuperhTable};
#[cfg(feature = "sh2")]
pub use superh::{verify_sh2_calls, verify_sh2_prefix};
#[cfg(feature = "sh4")]
pub use superh::{verify_sh4_calls, verify_sh4_prefix};
#[cfg(feature = "z80")]
mod z80;
#[cfg(feature = "sh2")]
pub use choice::{Sh2ChoiceError, Sh2LongwordChoice};
#[cfg(feature = "m68000")]
pub use mc68000::{
    M68000Dispatch, M68000DispatchContract, M68000DispatchError, M68000Prefix, M68000Routine,
    M68000TableError, M68000WordTable,
};
#[cfg(feature = "psx-r3000a")]
pub use paths::{PsxCallError, PsxCalls, PsxPathContract, PsxPathError, PsxPaths, PsxTable};
#[cfg(feature = "z80")]
pub use z80::{Z80ByteRoutes, Z80RouteError, Z80RouteExit};

#[cfg(feature = "psx-r3000a")]
use psx_r3000a::{Instruction as I, Register as R};

/// A local mapping from the value at the unsigned comparison to the
/// destination reached after the appropriate branch or jump slot.
#[derive(Debug, PartialEq, Eq)]
#[cfg(feature = "psx-r3000a")]
pub struct Dispatch {
    selector: R,
    jump: u32,
    cases: Vec<u32>,
    fallback: u32,
}

#[cfg(feature = "psx-r3000a")]
impl Dispatch {
    /// Register sampled by the comparison, before any address arithmetic.
    pub fn selector(&self) -> R {
        self.selector
    }

    /// Address of the non-linking JR, before its slot.
    pub fn jump(&self) -> u32 {
        self.jump
    }

    /// Destinations in selector order, including repeated destinations.
    pub fn cases(&self) -> &[u32] {
        &self.cases
    }

    /// Direct branch target for any selector outside the table.
    pub fn fallback(&self) -> u32 {
        self.fallback
    }

    /// Destination for any unsigned selector, including out-of-range inputs.
    pub fn destination(&self, value: u32) -> u32 {
        usize::try_from(value)
            .ok()
            .and_then(|i| self.cases.get(i))
            .copied()
            .unwrap_or(self.fallback)
    }
}

/// Failure to establish the dispatch mapping.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[cfg(feature = "psx-r3000a")]
pub enum Error {
    /// Invalid extent, alignment, row count or overlap.
    #[error("invalid dispatch or table placement")]
    Placement,
    /// The limit, branch, selector or default is invalid.
    #[error("invalid unsigned dispatch guard")]
    Guard,
    /// The inventory does not describe the required straight-line path.
    #[error("invalid dispatch instruction or slot at {0:#010x}")]
    Instruction(u32),
    /// The load address, load delay or target register was not established.
    #[error("unproved dispatch load or jump for selector {0}")]
    Path(u32),
    /// An actual table word is invalid or disagrees with this row.
    #[error("invalid dispatch destination {target:#010x} for selector {index}")]
    Destination {
        /// Zero-based row.
        index: u32,
        /// Absolute address read from the table.
        target: u32,
    },
}

#[cfg(feature = "psx-r3000a")]
fn unsigned_guard(selector: R, flag: R, limit: i16, a: R, b: R) -> bool {
    limit > 0
        && selector != flag
        && selector != R::ZERO
        && flag != R::ZERO
        && ((a == flag && b == R::ZERO) || (b == flag && a == R::ZERO))
}

/// Check a contiguous SLTIU, BEQ-to-default, slot, address calculation,
/// LW, load delay, JR and slot. Supply exactly the little-endian table
/// bytes at `base` and the expected absolute destination of each row.
/// A target cannot enter this sequence or the supplied table.
///
/// Enter at the comparison with no pending load. An aligned SW through
/// SP in the branch slot is allowed under the caller's stack-placement
/// obligation. Assume normal completion and immutable table bytes,
/// including through aliases. The consumer checks these conditions,
/// alternate entries and the code at each destination. The returned
/// mapping alone proves no call, return or whole-function property.
///
/// ```
/// use program_analysis::dispatch::verify_psx;
/// use psx_r3000a::{Instruction as I, Register as R};
///
/// let code = [
///     (0, I::Sltiu { rt: R::T0, rs: R::A0, immediate: 2 }),
///     (4, I::Beq { rs: R::T0, rt: R::ZERO, target: 0x80 }),
///     (8, I::Sll { rd: R::T0, rt: R::A0, shift: 2 }),
///     (12, I::Lw { rt: R::T1, base: R::T0, offset: 0x100 }),
///     (16, I::nop()),
///     (20, I::Jr { rs: R::T1 }),
///     (24, I::nop()),
/// ];
/// let bytes = [0x40, 0, 0, 0, 0x60, 0, 0, 0];
/// let table = verify_psx(&code, 0x100, &bytes, &[0x40, 0x60], 0x80)?;
/// assert_eq!(table.destination(1), 0x60);
/// assert_eq!(table.destination(2), table.fallback());
/// assert!(verify_psx(&code, 0x100, &bytes, &[0x60, 0x40], 0x80).is_err());
/// # Ok::<(), program_analysis::dispatch::Error>(())
/// ```
#[cfg(feature = "psx-r3000a")]
pub fn verify_psx(
    code: &[(u32, I)],
    base: u32,
    bytes: &[u8],
    expected: &[u32],
    fallback: u32,
) -> Result<Dispatch, Error> {
    PsxTable {
        code,
        base,
        bytes,
        expected,
        fallback,
    }
    .verify()
}

#[cfg(kani)]
mod proofs;
