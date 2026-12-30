//! Whole V30 and V30MZ repeat-prefixed memory strings.
//!
//! Supply register values **before the first iteration** of an instruction
//! that runs to completion without interference. [Repeat::events] lists all
//! possible accesses in CPU order. [Repeat::lengths] and [Repeat::exit]
//! describe allowed stops when each comparison may read arbitrary values.
//! No byte values, device behavior, interrupt restart, instruction stability
//! or board-specific aliases are inferred.
//!
//! See NEC [V Series instructions](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=137),
//! CMPBK, CMPM, LDM, MOVBK, STM and the repeat prefixes (pp. 124–128),
//! and [V30MZ hardware](https://www.renesas.com/en/document/lbr/v30mztm-hardware-preliminary#page=17),
//! §1.3 and §§3.4–3.5. The
//! [native V30 observations for A6 and A7](https://github.com/SingleStepTests/v30/blob/2ba1d259fa3fc9a334f2825595454d7fc70e539a/README.md#instruction-and-operand-notes)
//! confirm destination-first reads for repeated CMPS.

mod graph;
pub use graph::{Direction, StringAnalysis, StringCertificate, StringProfile, StringState};
mod inputs;
use inputs::{is_repeat, plan};
mod trace;
pub use trace::{Dependency, Event, Failure};

use super::{Policy, Reason};
use crate::alignment::Error;
use ::v30::{AnalysisPoint, CodeLocation, Instruction, Location};
use std::ops::RangeInclusive;
use typed_isa_core::AccessKind;

/// The memory action of each iteration, independent of operand size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// MOVS (MOVBK), from the source to ES:DI.
    Move,
    /// LODS (LDM), from the source to AL or AX.
    Load,
    /// STOS (STM), from AL or AX to ES:DI.
    Store,
    /// CMPS (CMPBK), subtract the destination from the source.
    Compare,
    /// SCAS (CMPM), subtract the destination from AL or AX.
    Scan,
}

/// Architectural role of a memory reference, including compare reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// SI within the default DS or an explicitly selected segment.
    Source,
    /// DI within ES.
    Destination,
}

/// Constraints on the last comparison. No comparison sets both ZF and CF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flags {
    /// No comparison ran. Both flags retain their entry values.
    Unchanged,
    /// At least one comparison ran. An unconstrained bit is `None`.
    Compared {
        /// Equality of the two compared values.
        zero: Option<bool>,
        /// Unsigned borrow from the subtraction.
        carry: Option<bool>,
    },
}

impl Flags {
    /// Check a transition between two (ZF, CF) pairs. The initial bits
    /// matter only when no comparison ran.
    pub fn permits(self, before: (bool, bool), after: (bool, bool)) -> bool {
        let (z, c) = after;
        match self {
            Self::Unchanged => before == after,
            Self::Compared { zero, carry } => {
                !(z && c) && zero.is_none_or(|b| b == z) && carry.is_none_or(|b| b == c)
            }
        }
    }
}

/// Count, index and flag constraints after a specific number of iterations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exit {
    /// Remaining element count.
    pub cx: u16,
    /// Source index. An unused, unknown index remains unknown.
    pub si: Option<u16>,
    /// Destination index. An unused, unknown index remains unknown.
    pub di: Option<u16>,
    /// Comparison result constraints. Other flags and loaded data are omitted.
    pub flags: Flags,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    Unequal,
    Equal,
    NoBorrow,
    Borrow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Operand {
    role: Role,
    kind: AccessKind,
    start: CodeLocation,
}

/// A validated REP, REPNE, REPC or REPNC instruction with concrete inputs
/// for every possible memory access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Repeat {
    operation: Operation,
    width: u8,
    stop: Option<Stop>,
    cx: u16,
    si: Option<u16>,
    di: Option<u16>,
    backward: bool,
    operands: [Option<Operand>; 2],
}

impl Repeat {
    /// Resolve one native V30 repetition. Supply CX and, when CX is nonzero,
    /// DF (0 or 1), used indices and runtime segment values. CS comes from
    /// placement. Unused SI and DI are preserved if supplied. Port strings,
    /// LOCK, unknown forms and any word starting at offset FFFFh are rejected.
    #[doc = concat!("\n# A move that reads its own output\n\n```rust\n",
        include_str!("../../examples/checked_v30_strings.rs"), "\n```")]
    pub fn v30(
        instruction: &Instruction,
        at: &AnalysisPoint,
        read: impl Fn(&Location) -> Option<u32> + Copy,
    ) -> Result<Self, Error> {
        ::v30::encode_bytes(instruction).map_err(|_| Error::Unsupported)?;
        plan(instruction, at, true, read).map_err(|(_, _, err)| err)
    }

    /// Resolve one validated V30MZ instruction, with the same input contract
    /// as [Self::v30]. V30MZ excludes carry prefixes and reads the source
    /// first for repeated CMPS.
    #[cfg(feature = "v30mz")]
    pub fn v30mz(
        instruction: &v30mz::Instruction,
        at: &AnalysisPoint,
        read: impl Fn(&Location) -> Option<u32> + Copy,
    ) -> Result<Self, Error> {
        plan(instruction.as_v_series(), at, false, read).map_err(|(_, _, err)| err)
    }

    /// Operation repeated by this instruction.
    pub fn operation(self) -> Operation {
        self.operation
    }

    /// Bytes per operand, even if a word wraps around the physical bus.
    pub fn width(self) -> u8 {
        self.width
    }

    /// Count is tested before an iteration, the comparison result after it.
    /// A nonzero comparison count therefore always runs at least once.
    pub fn lengths(self) -> RangeInclusive<u16> {
        let first = if self.stop.is_some() && self.cx != 0 {
            1
        } else {
            self.cx
        };
        first..=self.cx
    }

    /// Register constraints at an allowed stop. An exhausted counter
    /// permits any last comparison result, including an early-stop result.
    pub fn exit(self, completed: u16) -> Option<Exit> {
        if !self.lengths().contains(&completed) {
            return None;
        }
        let cx = self.cx - completed;
        let flags = match self.stop {
            None => Flags::Unchanged,
            Some(_) if completed == 0 => Flags::Unchanged,
            Some(stop) => {
                let (zero, carry) = match stop {
                    _ if cx == 0 => (None, None),
                    Stop::Unequal => (Some(false), None),
                    Stop::Equal => (Some(true), Some(false)),
                    Stop::NoBorrow => (None, Some(false)),
                    Stop::Borrow => (Some(false), Some(true)),
                };
                Flags::Compared { zero, carry }
            }
        };
        let mut result = Exit {
            cx,
            si: self.si,
            di: self.di,
            flags,
        };
        for op in self.operands.into_iter().flatten() {
            let next = Some(self.offset(op.start.off, completed));
            match op.role {
                Role::Source => result.si = next,
                Role::Destination => result.di = next,
            }
        }
        Some(result)
    }

    fn offset(self, start: u16, iteration: u16) -> u16 {
        let bytes = iteration.wrapping_mul(u16::from(self.width));
        if self.backward {
            start.wrapping_sub(bytes)
        } else {
            start.wrapping_add(bytes)
        }
    }
}

#[cfg(kani)]
mod proofs;
