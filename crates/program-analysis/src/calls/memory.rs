use super::{
    Contract, Machine, Origin, Permit, Policy, RegisterValue, RegisterValues, Store, Violation,
    WordContract, WordStore, guard::Guard, identity,
};
use crate::{ByteSpan, writes};
use std::collections::{BTreeMap, BTreeSet};
use typed_isa_core::PathStep;

// RegisterValues continues to carry constants, ranges and entry-register
// offsets. Only otherwise-unknown values need an extra word identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Memory<L> {
    cells: BTreeMap<u32, Option<Origin<L>>>,
    tags: Vec<(L, Origin<L>)>,
    pub(super) guard: Option<Guard<L>>,
}

impl<L: Copy + Eq> Memory<L> {
    pub(super) fn new(words: &BTreeSet<u32>) -> Self {
        Self {
            cells: words.iter().map(|&w| (w, Some(Origin::Word(w)))).collect(),
            tags: Vec::new(),
            guard: None,
        }
    }

    pub(super) fn word(&self, address: u32) -> Option<Origin<L>> {
        self.cells.get(&address).copied().flatten()
    }

    pub(super) fn tag(&self, reg: L) -> Option<Origin<L>> {
        self.tags.iter().find(|(r, _)| *r == reg).map(|(_, t)| *t)
    }

    pub(super) fn origin(&self, values: &RegisterValues<L>, reg: L) -> Option<Origin<L>> {
        Origin::of(values.get(&reg), self.tag(reg))
    }

    pub(super) fn contains(&self, address: u32) -> bool {
        self.cells.contains_key(&address)
    }

    pub(super) fn store(&mut self, word: u32, value: Option<Origin<L>>) {
        self.cells.insert(word, value);
        if self.guard.is_some_and(|g| g.word == word) {
            self.guard = None;
        }
    }

    pub(super) fn load(&mut self, word: u32, reg: L, values: &mut RegisterValues<L>) {
        self.assign(values, reg, self.word(word));
        self.guard = Some(Guard::load(word, reg));
    }

    fn assign(&mut self, values: &mut RegisterValues<L>, reg: L, origin: Option<Origin<L>>) {
        self.tags.retain(|(r, _)| *r != reg);
        let value = match origin {
            Some(Origin::Constant(n)) => RegisterValue::Constant(n),
            Some(Origin::Register(r)) => identity(r),
            Some(t) => {
                self.tags.push((reg, t));
                RegisterValue::Unknown
            }
            None => RegisterValue::Unknown,
        };
        values.set(reg, value);
    }

    pub(super) fn restore(&mut self, reg: L, tag: Option<Origin<L>>) {
        self.tags.retain(|(r, _)| *r != reg);
        if let Some(t) = tag {
            self.tags.push((reg, t));
        }
    }

    pub(super) fn join(&mut self, other: &Self) {
        self.tags.retain(|tag| other.tags.contains(tag));
        for (&word, value) in &mut self.cells {
            if *value != other.word(word) {
                *value = None;
            }
        }
        if self.guard != other.guard {
            self.guard = None;
        }
    }

    // Ask the register model for a pure copy with fresh input identities.
    // Computation, partial writes and pending loads destroy the old tag.
    pub(super) fn after<S: Machine<Location = L>>(
        &self,
        step: &PathStep<'_, S>,
        values: &RegisterValues<L>,
    ) -> Self {
        let mut next = self.clone();
        next.guard = self.guard.and_then(|g| g.after(step));
        if !self.tags.is_empty() {
            next.tags.clear();
            for &(reg, _) in &values.entries {
                let effects = writes::<S>(step.semantics, &reg);
                if effects.possible || S::delayed(step.instruction) == Some(reg) {
                    continue;
                }
                let source = if effects.exact {
                    let Some(source) = crate::values::snapshot::copied_input::<S>(
                        step.instruction,
                        step.point,
                        &reg,
                    ) else {
                        continue;
                    };
                    source
                } else {
                    reg
                };
                if let Some(t) = self.tag(source) {
                    next.tags.push((reg, t));
                }
            }
        }
        next
    }

    pub(super) fn check_exit(
        &self,
        contract: &WordContract<'_, L>,
        values: &RegisterValues<L>,
    ) -> Result<(), Violation<L>> {
        for &w in contract.preserves {
            if self.word(w) != Some(Origin::Word(w)) {
                return Err(Violation::Word(w));
            }
        }
        for &(w, v) in contract.writes {
            if self.word(w) != Some(v) {
                return Err(Violation::Word(w));
            }
        }
        for &(r, w) in contract.returns {
            if self.origin(values, r) != Some(Origin::Word(w)) {
                return Err(Violation::Result(r));
            }
        }
        Ok(())
    }

    pub(super) fn forget_capture(&mut self, site: u32) {
        self.tags.retain(|(_, t)| !t.captured_at(site));
        for value in self.cells.values_mut() {
            if value.is_some_and(|t| t.captured_at(site)) {
                *value = None;
            }
        }
    }

    pub(super) fn resume(
        &self,
        contract: &Contract<'_, L>,
        effects: &WordContract<'_, L>,
        inputs: &RegisterValues<L>,
        outputs: &mut RegisterValues<L>,
        capture: Option<(u32, u32)>,
    ) -> Self {
        let mut next = self.clone();
        next.guard = None;
        next.tags
            .retain(|(reg, _)| contract.preserves.contains(reg));
        for &(r, value) in contract.returns {
            if let RegisterValue::EntryOffset { base, offset: 0 } = value {
                next.restore(r, self.tag(base));
            }
        }
        for (&w, value) in &mut next.cells {
            if !effects.preserves.contains(&w) {
                *value = None;
            }
        }
        for &(w, source) in effects.writes {
            let value = match source {
                Origin::Constant(_) => Some(source),
                Origin::Register(r) => self.origin(inputs, r),
                Origin::Word(old) => self.word(old),
                Origin::Captured { .. } => unreachable!("validated contract"),
            };
            next.cells.insert(w, value);
        }
        for &(r, w) in effects.returns {
            let source = match capture {
                Some((site, word)) if w == word => Some(Origin::Captured { site, word }),
                _ => self.word(w),
            };
            next.assign(outputs, r, source);
        }
        next
    }
}

impl<L> Origin<L> {
    pub(super) fn captured_at(&self, pc: u32) -> bool {
        matches!(self, Origin::Captured { site, .. } if *site == pc)
    }
}

// The checked inventory consists of disjoint aligned words. A known
// store intersects one iff the word base lies between the aligned-down
// first byte and the inclusive last byte of the store.
fn grant<L>(
    permit: Permit,
    location: L,
    span: Option<ByteSpan>,
    full: bool,
    tracked: impl FnOnce(u32) -> bool,
    occupied: impl FnOnce(std::ops::RangeInclusive<u32>) -> bool,
) -> Result<Option<u32>, Violation<L>> {
    match permit {
        Permit::Word(address) if full && tracked(address) && span == ByteSpan::new(address, 4) => {
            Ok(Some(address))
        }
        Permit::Disjoint if !span.is_some_and(|s| occupied((s.first() & !3)..=s.last())) => {
            Ok(None)
        }
        _ => Err(Violation::Store(location)),
    }
}

impl<L: Copy + Eq, A: Fn(Store<'_, L>) -> Permit> Policy<'_, L, A> {
    pub(super) fn admit<S: Machine<Location = L>>(
        &self,
        store: Store<'_, L>,
        span: Option<ByteSpan>,
        full: bool,
        source: Option<Origin<L>>,
    ) -> Result<Option<WordStore<L>>, Violation<L>> {
        let entry = store.entry;
        let pc = store.pc;
        let location = *store.location;
        let fact = grant(
            (self.allow)(store),
            location,
            span,
            full,
            |address| self.words.contains(&address),
            |range| {
                self.words.range(range.clone()).next().is_some()
                    || self.literals.range(range).next().is_some()
            },
        )?
        .map(|address| WordStore { address, source });
        if let Some(log) = &self.observations
            && let Some(old) = log.borrow_mut().stores.insert(pc, fact)
            && old.map(|s| s.address) != fact.map(|s| s.address)
        {
            return Err(Violation::Store(location));
        }
        self.stores.borrow_mut().record(
            entry,
            pc,
            S::store_bytes(&location, span),
            fact.map(|s| s.address),
        );
        Ok(fact)
    }
}

#[cfg(kani)]
#[kani::proof]
fn grant_against_four_bytes() {
    let word = kani::any::<u32>() & !3;
    let literal = kani::any::<u32>() & !3;
    kani::assume(word != literal);
    let address: u32 = kani::any();
    let first: u32 = kani::any();
    let width: u32 = kani::any();
    let span = ByteSpan::new(first, width);
    let full: bool = kani::any();
    let check = |permit| {
        grant(
            permit,
            (),
            span,
            full,
            |a| a == word,
            |range| range.contains(&word) || range.contains(&literal),
        )
    };
    let touches = |base| {
        span.is_some_and(|s| {
            let byte = |at| s.first() <= at && at <= s.last();
            byte(base) || byte(base + 1) || byte(base + 2) || byte(base + 3)
        })
    };
    let disjoint = check(Permit::Disjoint);
    assert_eq!(disjoint.is_ok(), !touches(word) && !touches(literal));
    assert!(disjoint.ok().flatten().is_none());
    let result = check(Permit::Word(address));
    let exact = full && width == 4 && first == word && address == word;
    assert_eq!(result.is_ok(), exact);
    assert_eq!(result.ok().flatten(), exact.then_some(word));
    assert!(check(Permit::Reject).is_err());
}
