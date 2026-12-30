//! Close the two dispatch exits over one complete instruction inventory.

use super::{ByteSpan, Cpu, Dispatch, Error, Gpr, I, R, RegisterProfile, verify_psx};
use crate::{
    RegisterAnalysis, alignment,
    memory::{
        Image, ImageError, MappedError, MappedImage, Policy, Reason, StorageError, StorageWindow,
    },
};
use psx_r3000a::SemanticError;
use std::collections::{BTreeMap, BTreeSet};
use typed_isa_core::{AccessKind, FlowGraph};

mod calls;
pub use calls::{PsxCallError, PsxCalls};
mod graph;
mod prefix;
use graph::Node;

/// The exact inputs to [verify_psx]. Keep the original instructions and
/// immutable little-endian words together when extending the proof to the arms.
#[derive(Debug, Clone, Copy)]
pub struct PsxTable<'a> {
    /// From SLTIU through the table JR's mandatory slot, inclusive.
    pub code: &'a [(u32, I)],
    /// Address of the first word.
    pub base: u32,
    /// Four bytes for each admitted selector.
    pub bytes: &'a [u8],
    /// Expected absolute destinations, in selector order.
    pub expected: &'a [u32],
    /// Destination of the guard's taken branch.
    pub fallback: u32,
}

/// Obligations at the single entry, throughout the code and at every
/// completed JR ra slot. Empty permissions deny all data accesses.
#[derive(Debug, Default, Clone, Copy)]
pub struct PsxPathContract<'a> {
    /// Exact initial values of distinct GPRs excluding zero and the selector.
    /// Supply SP for a stack store in the guard slot.
    pub entry: &'a [(R, u32)],
    /// Additional GPRs that may never be written. RA and SP are implicit.
    pub preserves: &'a [R],
    /// Required GPR constants after every return slot.
    pub returns: &'a [(R, u32)],
    /// Logical permissions, including the table read and all slot accesses.
    pub memory: Policy<'a>,
    /// Stable storage identities. None assumes a flat, unaliased address
    /// space. A supplied map must cover code, table, protections and writes.
    pub windows: Option<&'a [StorageWindow]>,
}

/// The prefix, one continuation or the resulting graph failed its contract.
/// In image diagnostics the prefix precedes the supplied arm inventory.
#[derive(Debug, thiserror::Error)]
pub enum PsxPathError {
    /// The guard, schedule, table or expected destinations failed.
    #[error(transparent)]
    Table(#[from] Error),
    /// Invalid instruction or literal inventory.
    #[error(transparent)]
    Image(#[from] ImageError<SemanticError>),
    /// The mapping cannot protect the static inventory.
    #[error(transparent)]
    Storage(#[from] StorageError),
    /// A continuation or the guard store violated the image contract.
    #[error(transparent)]
    Mapped(#[from] MappedError<SemanticError>),
    /// A disallowed or duplicate entry fact.
    #[error("invalid dispatch input {0:?}")]
    Input(R),
    /// A data access in the prefix failed.
    #[error("dispatch access at {pc:#010x}: {reason}")]
    Access {
        /// Instruction address.
        pc: u32,
        /// Address or permission failure.
        reason: Reason,
    },
    /// A preserved register may be written, including in a slot.
    #[error("write to preserved {register:?} at {pc:#010x}")]
    Clobber {
        /// Instruction address.
        pc: u32,
        /// Register that must remain unwritten.
        register: R,
    },
    /// A constant is absent or wrong at a completed return.
    #[error("cannot establish {register:?} = {expected:#010x} after slot at {pc:#010x}")]
    Result {
        /// Return slot address.
        pc: u32,
        /// Observed register.
        register: R,
        /// Required value.
        expected: u32,
    },
    /// Missing arm or misaligned instruction.
    #[error("invalid arm address {0:#010x}")]
    Target(u32),
    /// An arm returns to a point inside the dispatch.
    #[error("reentry into dispatch at {0:#010x}")]
    Reentry(u32),
    /// An open edge, call, trap or unsupported return.
    #[error("unclosed dispatch exit at {0:#010x}")]
    Exit(u32),
    /// A read of a pending load or a pending result at a return.
    #[error("load delay at {0:#010x}")]
    Pending(u32),
    /// Different paths give this instruction incompatible slot owners.
    #[error("ambiguous dispatch slot at {0:#010x}")]
    Slot(u32),
    /// Code supplied outside all dispatch paths.
    #[error("detached instruction at {0:#010x}")]
    Detached(u32),
    /// A reachable point has no structural path to a return.
    #[error("no path to a return from {0:#010x}")]
    NoReturn(u32),
}

/// A checked graph for this table only. Edges leaving a branch or jump
/// slot are attached to that slot. Ordinary [FlowGraph] objects stay unchanged.
#[derive(Debug)]
pub struct PsxPaths {
    dispatch: Dispatch,
    nodes: BTreeMap<u32, Node>,
}

impl PsxTable<'_> {
    /// Recheck the local dispatch and close all cases and the default over
    /// `tails`. Each selector carries its own constants through the slots,
    /// even when destinations repeat. The default starts with an unknown
    /// out-of-range selector. Arm branches follow all structural successors.
    ///
    /// Supply a single-entry leaf routine, with no pending load on entry.
    /// Every instruction must be covered and have a path to a JR ra return.
    /// This allows loops with exits and does not prove termination. No calls,
    /// unresolved transfers, reentry into the prefix or unfinished loads at
    /// returns are admitted. Assume normal completion, stable storage and no
    /// outside writers or alternate entries during the routine.
    #[doc = concat!("\n# Two selectors sharing one store\n\n```rust\n",
        include_str!("../../examples/checked_psx_paths.rs"), "\n```")]
    pub fn verify_paths(
        &self,
        tails: &[(u32, I)],
        contract: &PsxPathContract<'_>,
    ) -> Result<PsxPaths, PsxPathError> {
        let targets = tails.iter().map(|&(pc, _)| pc).collect::<BTreeSet<_>>();
        let code = [self.code, tails].concat();
        let (paths, ()) = self.with_prefix(
            &code,
            contract,
            |paths, prefix, mapped| -> Result<_, PsxPathError> {
                let gprs = (0..32).map(|i| Gpr(R::new(i).unwrap())).collect::<Vec<_>>();
                for row in (0..self.expected.len()).map(Some).chain([None]) {
                    let target = row.map_or(self.fallback, |n| self.expected[n]);
                    if !targets.contains(&target) {
                        return Err(PsxPathError::Target(target));
                    }
                    let regs = prefix.registers(self.code, row, target)?;
                    let inputs = gprs
                        .iter()
                        .enumerate()
                        .skip(1)
                        .filter_map(|(i, &gpr)| regs[i].map(|v| (gpr, v)))
                        .collect::<Vec<_>>();
                    let facts = mapped.verify(target, &gprs, &inputs)?;
                    paths.add_arm(self.code.len(), &code, &facts, contract)?;
                }
                Ok(())
            },
        )?;
        Ok(paths)
    }

    // Both APIs check the exact same instruction, literal and mapping
    // inventory before assigning any contract to a destination.
    fn with_prefix<T, E: From<PsxPathError>>(
        &self,
        code: &[(u32, I)],
        contract: &PsxPathContract<'_>,
        visit: impl FnOnce(&mut PsxPaths, &prefix::Prefix, &MappedImage<'_, Cpu>) -> Result<T, E>,
    ) -> Result<(PsxPaths, T), E> {
        let dispatch = verify_psx(
            self.code,
            self.base,
            self.bytes,
            self.expected,
            self.fallback,
        )
        .map_err(PsxPathError::from)?;
        let words = self
            .bytes
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .map(|(i, &word)| (self.base + 4 * i as u32, word))
            .collect::<Vec<_>>();
        let image = Image::<Cpu>::new(code)
            .with_literals(&words)
            .prepare()
            .map_err(PsxPathError::from)?;
        let flat = [StorageWindow {
            logical: ByteSpan::ALL,
            space: 0,
            offset: 0,
        }];
        let mapped = image
            .map_storage(contract.windows.unwrap_or(&flat), &contract.memory)
            .map_err(PsxPathError::from)?;
        let mut paths = PsxPaths {
            dispatch,
            nodes: BTreeMap::new(),
        };
        let prefix = prefix::Prefix::new(self, &mapped, &words, contract, &mut paths)?;
        let result = visit(&mut paths, &prefix, &mapped)?;
        paths.finish(code, self.code.len())?;
        Ok((paths, result))
    }
}

impl PsxPaths {
    /// The ordered selector mapping, retaining duplicate rows.
    pub fn dispatch(&self) -> &Dispatch {
        &self.dispatch
    }

    /// Sorted distinct internal successors, or None outside the proof.
    /// A shared callee can have several continuation PCs. A root can
    /// also return to its external caller (see [Self::returns_to_caller]).
    pub fn successors(&self, pc: u32) -> Option<&[u32]> {
        self.nodes.get(&pc).map(|n| n.next.as_slice())
    }

    /// Whether this slot can return directly to the external caller.
    /// A function used as both a table destination and a callee may
    /// have internal successors as well. None means an unknown PC.
    pub fn returns_to_caller(&self, pc: u32) -> Option<bool> {
        self.nodes.get(&pc).map(|n| n.returns)
    }

    /// PCs where this GPR may be needed on entry. Include the caller's
    /// demand after each return slot when `live_on_return` is set. This
    /// structural union includes possible reads before a definite write.
    /// This refers to the *visible* register. A pending result can be
    /// needed even when the old value is dead. Merges can read a forwarded
    /// result. Zero has no incoming value. No instruction motion is certified.
    pub fn live_in(&self, register: R, live_on_return: bool) -> BTreeSet<u32> {
        if register == R::ZERO {
            return BTreeSet::new();
        }
        self.demand(1 << register.index(), live_on_return)
    }
}
