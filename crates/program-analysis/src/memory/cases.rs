//! Distinguish alternative valuations from multiple effects of one instruction.
use super::{MemoryProfile, Operand};
use crate::{RegisterAnalysis, alignment::Error, bounds::StridedSpan, choices};

/// Each inner list is the complete operand inventory for a possible
/// assignment of incoming address registers. A missing register
/// value is still an unresolved operand. Alternatives can overlap.
#[derive(Clone, Debug)]
pub struct MemoryCases<'a, L> {
    alternatives: Vec<Vec<Operand<'a, L>>>,
}

impl<'a, L> MemoryCases<'a, L> {
    /// Nonempty collection, even when the instruction has no operands.
    /// A split wrap or a repeated access stays within its own list.
    pub fn alternatives(&self) -> &[Vec<Operand<'a, L>>] {
        &self.alternatives
    }

    /// A single operand with equally spaced alternatives, sorted by
    /// address. Indices are zero-based ordinals, not original register
    /// values. No holes are added, and every span passed the profile's
    /// alignment rules. Returns None for a singleton or a compound access.
    pub fn strided(&self) -> Option<StridedSpan> {
        if self.alternatives.len() < 2 {
            return None;
        }
        let [first] = self.alternatives[0].as_slice() else {
            return None;
        };
        let initial = first.bytes.ok()?;
        let width = initial.last() - initial.first();
        let mut starts = Vec::with_capacity(self.alternatives.len());
        for case in &self.alternatives {
            let [op] = case.as_slice() else { return None };
            let bytes = op.bytes.ok()?;
            if !std::ptr::eq(first.source, op.source) || bytes.last() - bytes.first() != width {
                return None;
            }
            starts.push(bytes.first());
        }
        starts.sort_unstable();
        starts.dedup();
        let stride = starts.get(1)? - starts[0];
        if !starts.windows(2).all(|w| w[1] - w[0] == stride) {
            return None;
        }
        let last = u32::try_from(starts.len() - 1).ok()?;
        StridedSpan::new(starts[0], 0..=last, stride, width.checked_add(1)?, 1).ok()
    }
}

impl<S: MemoryProfile> RegisterAnalysis<S> {
    /// Resolve all possible accesses at this graph index. Retain
    /// [Self::memory_operands] unchanged when no refinement is needed
    /// or a complete set exceeds [crate::MAX_ALTERNATIVES].
    pub fn memory_cases(&self, index: usize) -> Option<MemoryCases<'_, S::Location>> {
        let exact = self.memory_operands(index)?;
        if exact.iter().any(|op| op.bytes == Err(Error::Unresolved)) {
            let incoming = self.before.get(index)?;
            if let Some(all) = choices::cases(
                &self.locations,
                |j| incoming[j].numbers(),
                |read| S::operands_with(self, index, read),
            ) && let Some(alternatives) = all.into_iter().collect::<Option<Vec<_>>>()
            {
                return Some(MemoryCases { alternatives });
            }
        }
        Some(MemoryCases {
            alternatives: vec![exact],
        })
    }
}
