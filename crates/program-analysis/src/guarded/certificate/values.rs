//! Direct containment queries. Do not read a register solution or use the
//! producer's transfer, output joins or fallback to ordinary outgoing facts.
use super::{GuardedProfile, GuardedState};
use crate::{MAX_ALTERNATIVES, RegisterAnalysis, choices};
use std::{hash::Hash, ops::RangeInclusive};
use typed_isa_core::LocatedPoint;

// The proposed slice is strictly increasing. A mask is only a sufficient
// bound. Check every possible result compatible with both bounds.
fn covers_bound(offer: &[u32], range: Option<RangeInclusive<u32>>, mask: Option<u32>) -> bool {
    if let Some(m) = mask.filter(|m| m.count_ones() <= MAX_ALTERNATIVES.ilog2()) {
        let mut seen = false;
        // Ascending submasks. Moving through the holes uses modular addition.
        let mut value = 0u32;
        for _ in 0..1usize << m.count_ones() {
            if range.as_ref().is_none_or(|r| r.contains(&value)) {
                seen = true;
                if offer.binary_search(&value).is_err() {
                    return false;
                }
            }
            value = value.wrapping_sub(m) & m;
        }
        return seen;
    }
    let Some(r) = range else {
        return false;
    };
    if r.is_empty() {
        return false;
    }
    let count = u64::from(*r.end()) + 1 - u64::from(*r.start());
    offer.iter().filter(|x| r.contains(x)).count() as u64 == count
}

fn includes(required: Option<&[u32]>, offer: &[u32]) -> bool {
    required.is_some_and(|xs| xs.iter().all(|x| offer.binary_search(x).is_ok()))
}

pub(super) fn registers<S: GuardedProfile>(
    base: &RegisterAnalysis<S>,
    (index, next): (usize, usize),
    state: &GuardedState,
    execute: bool,
    bindings: &[(usize, u32)],
    settling: &[usize],
    dest: &GuardedState,
) -> bool
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    let source = |j: usize| {
        bindings
            .iter()
            .find(|(k, _)| *k == j)
            .map(|(_, n)| std::slice::from_ref(n))
            .or_else(|| state.values[j].as_deref())
    };
    let original = |l: &S::Location| {
        let j = base.locations.iter().position(|r| r == l)?;
        let [n] = source(j)? else {
            return None;
        };
        Some(*n)
    };
    let facts = &base.graph().facts().instructions()[index];
    let ins = &base.instructions[index];
    let delayed = S::delayed(ins);
    for (j, l) in base.locations.iter().enumerate() {
        let Some(offer) = &dest.values[j] else {
            continue;
        };
        // Tracked flag values are checked against the destination key.
        if S::flag_value(dest.flags, l).is_some() {
            continue;
        }
        // Unknown delayed data cannot be justified by a finite offer.
        // A forwarded merge input sees that data one instruction earlier.
        let producing = delayed.as_ref() == Some(l);
        if settling.contains(&j)
            || (producing && S::delayed(&base.instructions[next]).as_ref() == Some(l))
        {
            return false;
        }
        if producing || !execute || !facts.semantics.may_write::<S>(l) {
            if !includes(source(j), offer) {
                return false;
            }
            continue;
        }
        let writes = crate::writes::<S>(&facts.semantics, l);
        let permitted = |read: &dyn Fn(&S::Location) -> Option<u32>| {
            let get = |x: &S::Location| S::flag_value(state.flags, x).or_else(|| read(x));
            if let Some(n) = S::written(ins, &facts.point, &facts.semantics, state.flags, l, get) {
                return offer.binary_search(&n).is_ok();
            }
            if !writes.exact || writes.possible || writes.overlap.is_some() {
                return false;
            }
            if let Some((reg, n)) = base.literal_write(index)
                && reg == l
            {
                return offer.binary_search(&n).is_ok();
            }
            let value = S::value(ins, &facts.point, l, |x| get(x).into());
            if let Some(n) = value.constant() {
                return offer.binary_search(&n).is_ok();
            }
            covers_bound(
                offer,
                value.unsigned_range(),
                S::result_mask(ins, &facts.point, l, get),
            )
        };
        // Every valuation has to fit. An oversized product must pass as a
        // single unsplit expression, with all unbound alternatives unknown.
        if !choices::cases(&base.locations, source, permitted).map_or_else(
            || permitted(&original),
            |answers| answers.into_iter().all(|ok| ok),
        ) {
            return false;
        }
    }
    true
}

// Compare the mask test with the four mathematical subsets of two
// independent bit positions. Both positions, including bit 31, vary.
#[cfg(kani)]
#[kani::proof]
#[kani::unwind(7)]
fn guard_sparse_coverage() {
    let a: u8 = kani::any();
    let b: u8 = kani::any();
    kani::assume(a < b && b < 32);
    let low = 1u32 << a;
    let high = 1u32 << b;
    let mask = low | high;
    let start: u32 = kani::any();
    let end: u32 = kani::any();
    let range = start..=end;
    let some = range.contains(&0)
        || range.contains(&low)
        || range.contains(&high)
        || range.contains(&mask);
    let offered = [0, low, mask];
    assert_eq!(
        covers_bound(&offered, Some(range.clone()), Some(mask)),
        some && !range.contains(&high)
    );
}
