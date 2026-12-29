//! A bounded union of register values over the same worklist as definitions.
//! Losing a bound always means unknown, never a sample of the alternatives.
use crate::{RegisterValue, Value};
use std::{cell::Cell, sync::Arc};

/// Maximum values per tracked location and maximum valuations per expression.
/// Larger sets lose the refinement. The underlying constant analysis is independent.
pub const MAX_ALTERNATIVES: usize = 256;

#[derive(Debug, Clone)]
pub(super) struct Tracked {
    pub value: Value,
    // A known constant already provides a singleton without allocating.
    alternatives: Option<Arc<[u32]>>,
}

impl Tracked {
    pub fn new(value: Value) -> Self {
        Self {
            value,
            alternatives: None,
        }
    }

    pub fn numbers(&self) -> Option<&[u32]> {
        self.value
            .constant
            .as_ref()
            .map(std::slice::from_ref)
            .or(self.alternatives.as_deref())
    }

    pub fn join(&mut self, other: &Self) -> bool {
        if self.value.constant == other.value.constant && self.alternatives == other.alternatives {
            return self.value.join(&other.value);
        }
        let next = self.numbers().zip(other.numbers()).and_then(|(a, b)| {
            let mut union = a.to_vec();
            union.extend_from_slice(b);
            union.sort_unstable();
            union.dedup();
            (union.len() <= MAX_ALTERNATIVES).then(|| Arc::from(union))
        });
        let changed = self.alternatives != next;
        self.alternatives = next;
        self.value.join(&other.value) || changed
    }

    pub fn refine<'a, L: Eq>(
        &mut self,
        locations: &[L],
        source: impl Fn(usize) -> Option<&'a [u32]>,
        eval: impl Fn(&dyn Fn(&L) -> Option<u32>) -> (RegisterValue<L>, Option<u32>),
    ) {
        if self.value.constant.is_some() {
            return;
        }
        let Some(results) = cases(locations, source, eval) else {
            return;
        };
        let mut numbers = Vec::new();
        for (result, mask) in results {
            let interval = result.unsigned_range();
            if let Some(bits) = mask.filter(|m| m.count_ones() <= MAX_ALTERNATIVES.ilog2()) {
                // Enumerate every submask, including zero. The range
                // alone need not describe these holes or fit the budget.
                let previous = numbers.len();
                let mut n = bits;
                loop {
                    if interval.as_ref().is_none_or(|r| r.contains(&n)) {
                        numbers.push(n);
                    }
                    if n == 0 {
                        break;
                    }
                    n = (n - 1) & bits;
                }
                if numbers.len() == previous {
                    return;
                }
            } else {
                let Some(range) = interval else { return };
                if range.is_empty() || range.end() - range.start() >= MAX_ALTERNATIVES as u32 {
                    return;
                }
                numbers.extend(range);
            }
            if numbers.len() > MAX_ALTERNATIVES {
                numbers.sort_unstable();
                numbers.dedup();
                if numbers.len() > MAX_ALTERNATIVES {
                    return;
                }
            }
        }
        numbers.sort_unstable();
        numbers.dedup();
        self.alternatives = Some(numbers.into());
    }
}

type Split<'a> = Cell<Option<(usize, &'a [u32])>>;

// A missing binding may request a split, but subsequent reads in this
// evaluation cannot replace the first request or change an existing binding.
fn read_binding<'a>(
    j: usize,
    values: &'a [u32],
    bindings: &[(usize, u32)],
    split: &Split<'a>,
) -> Option<u32> {
    if let [n] = values {
        return Some(*n);
    }
    if let Some(&(_, n)) = bindings.iter().find(|&&(k, _)| k == j) {
        return Some(n);
    }
    if split.get().is_none() {
        split.set(Some((j, values)));
    }
    None
}

fn can_split(done: usize, pending: usize, children: usize) -> bool {
    children != 0 && done + pending + children <= MAX_ALTERNATIVES
}

// Branch only on the values actually requested by the profile. Repeated
// reads of one location share a binding. Different registers are independent,
// so the product covers every arrival even after correlations have been lost.
// Each split adds at least one leaf. On overflow discard the entire result.
pub(super) fn cases<'a, L: Eq, T>(
    locations: &[L],
    source: impl Fn(usize) -> Option<&'a [u32]>,
    eval: impl Fn(&dyn Fn(&L) -> Option<u32>) -> T,
) -> Option<Vec<T>> {
    cases_with_bindings(locations, source, eval, |result, _| result)
}

// A producer of branch flags can keep the input alternatives that
// established each outcome. Only complete leaves receive bindings, and
// exceeding the budget discards the whole collection as in `cases`.
pub(super) fn cases_with_bindings<'a, L: Eq, T, U>(
    locations: &[L],
    source: impl Fn(usize) -> Option<&'a [u32]>,
    eval: impl Fn(&dyn Fn(&L) -> Option<u32>) -> T,
    leaf: impl Fn(T, Vec<(usize, u32)>) -> U,
) -> Option<Vec<U>> {
    let mut pending = vec![Vec::new()];
    let mut completed = Vec::new();
    while let Some(bindings) = pending.pop() {
        let split = Cell::new(None);
        let result = eval(&|l| {
            let j = locations.iter().position(|r| r == l)?;
            read_binding(j, source(j)?, &bindings, &split)
        });
        if let Some((j, values)) = split.get() {
            if !can_split(completed.len(), pending.len(), values.len()) {
                return None;
            }
            for &n in values.iter().rev() {
                let mut next = bindings.clone();
                next.push((j, n));
                pending.push(next);
            }
        } else {
            completed.push(leaf(result, bindings));
        }
    }
    Some(completed)
}

#[cfg(kani)]
mod proofs;
