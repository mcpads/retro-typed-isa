//! A relation is evidence from the program. A proposed stride by itself
//! cannot establish an address, even when the index is bounded.

use super::{Machine, RegisterValue, RegisterValues, identity};
use crate::writes;
use typed_isa_core::PathStep;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Cursor<L> {
    pointer: L,
    index: L,
    stride: u32,
    base: Option<u32>,
}

impl<L: Copy + Eq> Cursor<L> {
    pub(super) fn valid<S: Machine<Location = L>>(queries: &[(L, L, u32)], domain: &[L]) -> bool {
        let gpr = |r: &L| {
            domain.contains(r)
                && S::entry_base(r)
                && *r != S::SP
                && *r != S::LINK
                && S::initial(r).is_none()
        };
        queries.iter().enumerate().all(|(i, (p, index, stride))| {
            gpr(p)
                && gpr(index)
                && *stride > 0
                && !queries.iter().any(|(q, _, _)| q == index)
                && !queries[..i].iter().any(|(q, _, _)| q == p)
        })
    }

    pub(super) fn new(&(pointer, index, stride): &(L, L, u32)) -> Self {
        Self {
            pointer,
            index,
            stride,
            base: None,
        }
    }

    pub(super) fn join(&mut self, other: &Self) {
        if self.base != other.base {
            self.base = None;
        }
    }

    fn observed(&self, values: &RegisterValues<L>) -> Option<u32> {
        let address = values.get(&self.pointer).constant()?;
        let i = values.get(&self.index).constant()?;
        Some(address.wrapping_sub(i.wrapping_mul(self.stride)))
    }

    pub(super) fn resume(&mut self, preserves: &[L], outputs: &RegisterValues<L>) {
        if !preserves.contains(&self.pointer) || !preserves.contains(&self.index) {
            self.base = self.observed(outputs);
        }
    }

    pub(super) fn advance<S: Machine<Location = L>>(
        &mut self,
        step: &PathStep<'_, S>,
        after: &RegisterValues<L>,
    ) {
        // Ask the profile if this exact write is a constant increment
        // of the same input. A delayed write is never an increment.
        let delta = |r: L| {
            let effect = writes::<S>(step.semantics, &r);
            if effect.possible || S::delayed(step.instruction) == Some(r) {
                return None;
            }
            if !effect.exact {
                return Some(0);
            }
            S::value(step.instruction, step.point, &r, |l| identity(*l)).offset_from(&r)
        };
        self.base = self.observed(after).or_else(|| {
            let p = delta(self.pointer)?;
            let i = delta(self.index)?;
            Some(
                self.base?
                    .wrapping_add_signed(p)
                    .wrapping_sub((i as u32).wrapping_mul(self.stride)),
            )
        });
    }

    pub(super) fn refine(&self, values: &mut RegisterValues<L>) {
        let Some(base) = self.base else { return };
        let Some(range) = values.get(&self.index).unsigned_range() else {
            return;
        };
        let at = |i: u32| base.checked_add(i.checked_mul(self.stride)?);
        if let (Some(min), Some(max)) = (at(*range.start()), at(*range.end())) {
            values.set(
                self.pointer,
                if min == max {
                    RegisterValue::Constant(min)
                } else {
                    RegisterValue::UnsignedRange { min, max }
                },
            );
        }
    }
}

#[cfg(kani)]
mod proofs;
