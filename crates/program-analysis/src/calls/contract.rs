use super::{Machine, RegisterValue, RegisterValues, Violation, identity};
use std::{collections::BTreeSet, ops::RangeInclusive};

/// Conditions at a function's entry and normal returns. Unmentioned
/// registers are volatile. SP is always balanced. A preserved register
/// denotes its exact entry bit pattern, not merely an equal numeric range.
///
/// Locations must be distinct within each list. A required numeric input
/// cannot also be a symbolic entry identity. Only ordinary GPRs can have
/// bounds or serve as relative result bases. SP, link and architectural
/// constants cannot have numeric requirements or result declarations.
#[derive(Debug, Clone, Copy)]
pub struct Contract<'a, L> {
    /// Writable bytes starting at entry SP. A caller must provide this
    /// many bytes and cannot rely on any of them after the call.
    pub stack_arguments: u32,
    /// Aligned (byte offset from entry SP, register) outputs beyond the
    /// writable argument area. Each must hold this register's entry value
    /// at every return. A caller must own the whole word in its frame.
    /// No permission is granted for bytes between the declared outputs.
    pub saves: &'a [(u32, L)],
    /// Inclusive unsigned bounds on incoming registers.
    pub requires: &'a [(L, RangeInclusive<u32>)],
    /// Registers with their incoming values after the return slot.
    pub preserves: &'a [L],
    /// Guaranteed constants, inclusive bounds or offsets from an entry
    /// register. Unknown and overlapping output declarations are invalid.
    pub returns: &'a [(L, RegisterValue<L>)],
}

impl<L> Default for Contract<'_, L> {
    fn default() -> Self {
        Self {
            stack_arguments: 0,
            saves: &[],
            requires: &[],
            preserves: &[],
            returns: &[],
        }
    }
}

impl<L: Copy + Eq> Contract<'_, L> {
    pub(super) fn valid<S: Machine<Location = L>>(
        &self,
        domain: &[L],
        bounds: &mut Bounds,
    ) -> bool {
        let variable = |l: &L| domain.contains(l) && *l != S::SP && S::initial(l).is_none();
        let word = |l: &L| variable(l) && *l != S::LINK && S::entry_base(l);
        let parameter = |l: &L| self.requires.iter().any(|(r, _)| r == l);
        if self.stack_arguments > i32::MAX as u32 || !self.stack_arguments.is_multiple_of(4) {
            return false;
        }
        for (i, (offset, reg)) in self.saves.iter().enumerate() {
            if !word(reg)
                || parameter(reg)
                || !offset.is_multiple_of(4)
                || *offset < self.stack_arguments
                || *offset > i32::MAX as u32 - 4
                || self.saves[..i]
                    .iter()
                    .any(|(at, r)| at == offset || r == reg)
            {
                return false;
            }
        }
        for (i, (l, range)) in self.requires.iter().enumerate() {
            if !word(l) || self.requires[..i].iter().any(|(r, _)| r == l) || !bounds.add(range) {
                return false;
            }
        }
        for (i, l) in self.preserves.iter().enumerate() {
            if !variable(l) || self.preserves[..i].contains(l) || parameter(l) {
                return false;
            }
        }
        for (i, (l, result)) in self.returns.iter().enumerate() {
            if !word(l)
                || self.preserves.contains(l)
                || self.returns[..i].iter().any(|(r, _)| r == l)
            {
                return false;
            }
            match result {
                RegisterValue::EntryOffset { base, .. } if word(base) && !parameter(base) => {}
                _ if result
                    .unsigned_range()
                    .is_some_and(|range| bounds.add(&range)) => {}
                _ => return false,
            }
        }
        true
    }

    pub(super) fn entry<S: Machine<Location = L>>(&self, l: L) -> RegisterValue<L> {
        if let Some(value) = S::initial(&l) {
            return RegisterValue::Constant(value);
        }
        if let Some((_, range)) = self.requires.iter().find(|(r, _)| *r == l) {
            return numeric(*range.start(), *range.end());
        }
        identity(l)
    }

    pub(super) fn check_exit(&self, values: &RegisterValues<L>) -> Result<(), Violation<L>> {
        for l in self.preserves {
            if values.get(l) != identity(*l) {
                return Err(Violation::Preservation(*l));
            }
        }
        for (l, claim) in self.returns {
            let actual = values.get(l);
            if !claim
                .unsigned_range()
                .map_or_else(|| actual == *claim, |r| within(&actual, &r))
            {
                return Err(Violation::Result(*l));
            }
        }
        Ok(())
    }

    pub(super) fn apply<S: Machine<Location = L>>(
        &self,
        target: u32,
        inputs: &RegisterValues<L>,
    ) -> Result<RegisterValues<L>, Violation<L>> {
        for (reg, required) in self.requires {
            if !within(&inputs.get(reg), required) {
                return Err(Violation::Argument(target, *reg));
            }
        }
        let mut outputs = inputs.returning(self.preserves, self.returns);
        for (l, v) in &mut outputs.entries {
            if *l == S::SP || S::initial(l).is_some() || self.preserves.contains(l) {
                continue;
            }
            *v = match self.returns.iter().find(|(r, _)| r == l) {
                Some((_, RegisterValue::EntryOffset { base, offset })) => {
                    inputs.get(base).add_signed(*offset)
                }
                Some((_, RegisterValue::UnsignedRange { min, max })) => numeric(*min, *max),
                Some((_, value)) => *value,
                None => RegisterValue::Unknown,
            };
        }
        Ok(outputs)
    }
}

fn within<L>(value: &RegisterValue<L>, bound: &RangeInclusive<u32>) -> bool {
    value
        .unsigned_range()
        .is_some_and(|r| bound.contains(r.start()) && bound.contains(r.end()))
}

fn numeric<L>(min: u32, max: u32) -> RegisterValue<L> {
    if min == max {
        RegisterValue::Constant(min)
    } else {
        RegisterValue::UnsignedRange { min, max }
    }
}

// Rounding to a finite set of landmarks keeps widening loops finite.
// Every declared guarantee and precondition is representable exactly.
pub(super) struct Bounds(BTreeSet<u32>);

impl Default for Bounds {
    fn default() -> Self {
        Self(BTreeSet::from([0, 1, 255, 65535, u32::MAX]))
    }
}

impl Bounds {
    pub(super) fn limit(&mut self, n: u32) {
        self.0.extend([n - 1, n]);
    }

    fn add(&mut self, range: &RangeInclusive<u32>) -> bool {
        self.0.extend([*range.start(), *range.end()]);
        if range.start() == range.end() && *range.start() > 0 {
            self.limit(*range.start());
        }
        !range.is_empty()
    }

    pub(super) fn join<L: Copy + Eq>(
        &self,
        a: RegisterValue<L>,
        b: RegisterValue<L>,
    ) -> RegisterValue<L> {
        if a == b {
            return a;
        }
        let (Some(a), Some(b)) = (a.unsigned_range(), b.unsigned_range()) else {
            return RegisterValue::Unknown;
        };
        let min = *a.start().min(b.start());
        let max = *a.end().max(b.end());
        let lo = *self.0.range(..=min).next_back().unwrap();
        let hi = *self.0.range(max..).next().unwrap();
        numeric(lo, hi)
    }
}

#[cfg(kani)]
mod proofs;
