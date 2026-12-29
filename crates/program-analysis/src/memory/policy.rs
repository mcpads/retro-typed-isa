//! Authorize data accesses independently of ISA facts and address mapping.

use super::{MemoryProfile, Operand};
use crate::{
    ByteSpan, RegisterAnalysis,
    alignment::{Access, Error},
    bounds::StridedSpan,
};
use std::hash::Hash;
use typed_isa_core::{AccessKind, LocatedPoint};

/// Independent permissions in one logical CPU byte space. Every contiguous
/// part must fit a single interval. Adjacent intervals do not grant access
/// to a wider operand spanning both. An empty list allows no such access.
#[derive(Debug, Default, Clone, Copy)]
pub struct Policy<'a> {
    /// Allowed data reads, including pointer and stack reads.
    pub readable: &'a [ByteSpan],
    /// Allowed data writes, including conditional and stack writes.
    pub writable: &'a [ByteSpan],
    /// Any overlap denies a write even inside a writable interval.
    pub protected: &'a [ByteSpan],
}

/// Reason one operand could not be approved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Reason {
    /// The profile could not establish an aligned concrete access.
    #[error(transparent)]
    Address(#[from] Error),
    /// No interval of the requested kind covers the entire operand.
    #[error("{:#010x}..={:#010x} outside permitted ranges",.bytes.first(),.bytes.last())]
    Outside {
        /// Attempted contiguous byte interval.
        bytes: ByteSpan,
    },
    /// A write includes a byte in a protected interval.
    #[error("write reaches protected byte {address:#010x} in region {region}")]
    Protected {
        /// Index into [Policy::protected].
        region: usize,
        /// First overlapping byte in this region.
        address: u32,
    },
}

/// The source of a failed whole-graph permission check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Violation {
    /// No memory inventory is available for a reachable instruction.
    #[error("missing memory inventory at input {input}")]
    Missing {
        /// Offset in the original instruction inventory.
        input: usize,
    },
    /// A possible memory access fails the policy.
    #[error("input {input}, memory operand {operand} ({kind:?}): {reason}")]
    Operand {
        /// Index in the original instruction inventory.
        input: usize,
        /// Index in the instruction's resolved operand list, including split portions.
        operand: usize,
        /// Access direction, including both sides of a read-modify-write.
        kind: AccessKind,
        /// Address or permission failure.
        #[source]
        reason: Reason,
    },
}

/// First failed transfer in a progression, in the original index space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("index {index} fails memory policy ({reason})")]
pub struct StridedViolation {
    /// Index supplied to the address expression.
    pub index: u32,
    /// The same failure as checking this element in isolation.
    #[source]
    pub reason: Reason,
}

impl Policy<'_> {
    // Apply the same failure ordering and source indices to one assignment
    // of operands in both structural and refined graph checks.
    pub(crate) fn check_operands<L, E: From<Violation>>(
        &self,
        input: usize,
        operands: &[Operand<'_, L>],
        mut check_write: impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<(), E> {
        for (operand, op) in operands.iter().enumerate() {
            let kind = op.source.kind;
            let violation = |reason| Violation::Operand {
                input,
                operand,
                kind,
                reason,
            };
            let bytes = op.bytes.map_err(|err| violation(Reason::Address(err)))?;
            self.check(Access { kind, bytes }).map_err(violation)?;
            if kind == AccessKind::Write {
                check_write(input, operand, bytes)?;
            }
        }
        Ok(())
    }

    /// Apply [Self::check] to all selected transfers, skipping gaps.
    /// Work depends on the permission ranges, independent of the number
    /// of transfers. Return the first violation in ascending index order.
    pub fn check_strided(
        &self,
        kind: AccessKind,
        spans: StridedSpan,
    ) -> Result<(), StridedViolation> {
        let allowed = match kind {
            AccessKind::Read => self.readable,
            AccessKind::Write => self.writable,
        };
        let outside = spans.first_outside(allowed);
        let blocked = self
            .protected
            .iter()
            .filter(|_| kind == AccessKind::Write)
            .filter_map(|&area| spans.first_overlap(area))
            .min();
        if let Some(index) = outside.into_iter().chain(blocked).min() {
            let bytes = spans.element(index).expect("projected element");
            self.check(Access { kind, bytes })
                .map_err(|reason| StridedViolation { index, reason })?;
        }
        Ok(())
    }

    /// Check a single resolved access, such as an [alignment](crate::alignment)
    /// result. The caller must include all operands of interest.
    pub fn check(&self, access: Access) -> Result<(), Reason> {
        let bytes = access.bytes;
        let allowed = match access.kind {
            AccessKind::Read => self.readable,
            AccessKind::Write => {
                if let Some((region, blocked)) = self
                    .protected
                    .iter()
                    .enumerate()
                    .find(|(_, p)| p.overlaps(bytes))
                {
                    return Err(Reason::Protected {
                        region,
                        address: blocked.first().max(bytes.first()),
                    });
                }
                self.writable
            }
        };
        if allowed.iter().any(|r| r.contains(bytes)) {
            Ok(())
        } else {
            Err(Reason::Outside { bytes })
        }
    }
}

impl<S: MemoryProfile> RegisterAnalysis<S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Check every possible memory effect in the reachable graph, using
    /// the pre-instruction values visible on that graph. Reject unresolved
    /// addresses. Opaque exits, device effects, aliases and external code
    /// require independent evidence. No path is pruned by this check.
    pub fn verify_memory(&self, policy: &Policy<'_>) -> Result<(), Violation> {
        self.verify_memory_with(policy, |_, _, _| Ok(()))
    }

    pub(super) fn verify_memory_with<E: From<Violation>>(
        &self,
        policy: &Policy<'_>,
        mut check_write: impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<(), E> {
        for index in 0..self.graph().facts().instructions().len() {
            self.verify_memory_at(index, policy, &mut check_write)?;
        }
        Ok(())
    }

    pub(super) fn verify_memory_at<E: From<Violation>>(
        &self,
        index: usize,
        policy: &Policy<'_>,
        mut check_write: impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<(), E> {
        let input = self.graph().input_index(index).expect("graph instruction");
        let cases = self
            .memory_cases(index)
            .ok_or(Violation::Missing { input })?;
        if let Some(series) = cases.strided() {
            let kind = cases.alternatives()[0][0].source.kind;
            policy
                .check_strided(kind, series)
                .map_err(|e| Violation::Operand {
                    input,
                    operand: 0,
                    kind,
                    reason: e.reason,
                })?;
            if kind == AccessKind::Write {
                for i in series.indices() {
                    check_write(input, 0, series.element(i).expect("selected element"))?;
                }
            }
            return Ok(());
        }
        for operands in cases.alternatives() {
            policy.check_operands(input, operands, &mut check_write)?;
        }
        Ok(())
    }
}
