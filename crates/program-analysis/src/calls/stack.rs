use super::comparison::Predicate;
use super::cursor::Cursor;
use super::{
    Bounds, Contract, Function, Machine, Origin, Permit, Policy, RegisterValue, RegisterValues,
    Store, Summary, Transfer, Violation,
    architecture::{Action, Address},
    arguments::{Arguments, StackWord},
    memory::Memory,
};
use crate::KnownBits;
use std::collections::{BTreeMap, BTreeSet};
use typed_isa_core::{AccessKind, AccessOccurrence, LocatedPoint, PathStep};

// A live access expressed in entry-SP coordinates. Incoming argument
// bytes may be written but cannot establish a saved register value.
pub(super) struct Slot {
    pub(super) at: i32,
    pub(super) tracked: bool,
}

impl Slot {
    pub(super) fn checked<L>(
        sp: i32,
        displacement: i32,
        width: u8,
        contract: &Contract<'_, L>,
    ) -> Option<Self> {
        let width = i32::from(width);
        if !matches!(width, 1 | 2 | 4) || displacement < 0 || displacement % width != 0 {
            return None;
        }
        let end = displacement.checked_add(width)?;
        // sp is nonpositive. Its magnitude and stack_arguments both fit i32.
        let at = sp + displacement;
        let output = at >= 0
            && contract
                .saves
                .iter()
                .any(|&(offset, _)| offset == (at as u32 & !3));
        if !output && end as u32 > sp.unsigned_abs() + contract.stack_arguments {
            return None;
        }
        Some(Self {
            at,
            tracked: at < 0 || output,
        })
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Saved<L> {
    value: RegisterValue<L>,
    bits: KnownBits,
    tag: Option<Origin<L>>,
    // Never use a status save as a full GPR or vice versa.
    status: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Frame<L> {
    pub(super) values: RegisterValues<L>,
    pub(super) memory: Memory<L>,
    predicate: Option<Predicate<L>>,
    cursors: Vec<Cursor<L>>,
    live_reads: BTreeSet<u32>,
    // Load site and accumulated word delta, only within a declared interval.
    #[cfg(feature = "field-routines")]
    pub(super) pending_update: Option<(u32, i32)>,
    pub(super) transfer: Option<Transfer>,
    sp: i32,
    words: BTreeMap<i32, Saved<L>>,
}

impl<L: Copy + Eq> Frame<L> {
    pub(super) fn new<S: Machine<Location = L>>(
        domain: &[L],
        contract: &Contract<'_, L>,
        tracked: &BTreeSet<u32>,
        cursors: &[(L, L, u32)],
    ) -> Self {
        Self {
            memory: Memory::new(tracked),
            predicate: None,
            cursors: cursors.iter().map(Cursor::new).collect(),
            live_reads: BTreeSet::new(),
            #[cfg(feature = "field-routines")]
            pending_update: None,
            values: RegisterValues::new(
                domain
                    .iter()
                    .map(|&l| (l, contract.entry::<S>(l)))
                    .collect(),
            ),
            sp: 0,
            transfer: None,
            words: BTreeMap::new(),
        }
    }

    pub(super) fn depth(&self) -> u32 {
        self.sp.unsigned_abs()
    }

    pub(super) fn arguments(&self, bytes: u32) -> Arguments<L> {
        // Incoming bytes can be lent to a callee but are never private
        // saves. A status save cannot stand in for a general data word.
        let end = self.sp + bytes.min(self.depth()) as i32;
        let words = self
            .words
            .range(self.sp..end)
            .filter(|(_, saved)| !saved.status)
            .map(|(&at, saved)| {
                let value = saved.value;
                (
                    at.abs_diff(self.sp),
                    StackWord {
                        value,
                        bits: saved.bits,
                        origin: Origin::of(value, saved.tag),
                    },
                )
            });
        Arguments::new(bytes, words)
    }

    pub(super) fn join(&self, other: &Self, bounds: &Bounds) -> Option<Self> {
        if self.sp != other.sp || self.transfer != other.transfer {
            return None;
        }
        #[cfg(feature = "field-routines")]
        if self.pending_update != other.pending_update {
            return None;
        }
        let mut result = self.clone();
        result.memory.join(&other.memory);
        result.live_reads.retain(|pc| other.live_reads.contains(pc));
        if result.predicate != other.predicate {
            result.predicate = None;
        }
        result
            .values
            .join_with(&other.values, |a, b| bounds.join(a, b));
        result.words.retain(|offset, saved| {
            let Some(incoming) = other.words.get(offset) else {
                return false;
            };
            if saved.status != incoming.status {
                return false;
            }
            saved.bits = saved.bits.join(incoming.bits);
            saved.value = bounds.join(saved.value, incoming.value);
            if saved.tag != incoming.tag {
                saved.tag = None;
            }
            saved.value != RegisterValue::Unknown
                || saved.tag.is_some()
                || saved.bits != KnownBits::UNKNOWN
        });
        for (cursor, other) in result.cursors.iter_mut().zip(&other.cursors) {
            cursor.join(other);
            cursor.refine(&mut result.values);
        }
        Some(result)
    }

    pub(super) fn refine(&mut self, src: u32, dst: u32) {
        if let Some(guard) = &mut self.memory.guard {
            guard.edge(src, dst);
        }
        Predicate::edge(src, dst, &mut self.predicate, &mut self.values);
        for cursor in &self.cursors {
            cursor.refine(&mut self.values);
        }
    }

    pub(super) fn resume<S: Machine<Location = L>>(
        &mut self,
        site: u32,
        target: Option<u32>,
        summary: &Summary<'_, L>,
        body: &super::inventory::Body<'_, S>,
    ) -> Result<(), Violation<L>> {
        let callee = &summary.contract;
        self.predicate = None;
        self.live_reads.clear();
        let mut outputs = callee
            .apply::<S>(target.unwrap_or(site), &self.values)
            .map_err(|e| match (target, e) {
                (None, Violation::Argument(_, r)) => Violation::CallbackArgument(site, r),
                (_, e) => e,
            })?;
        let capture = body.captures.get(&site).map(|&word| (site, word));
        if let Some((_, w)) = capture {
            if !summary.words.returns.iter().any(|(_, word)| w == *word) {
                return Err(Violation::Capture(site));
            }
            self.memory.forget_capture(site);
            self.words
                .retain(|_, saved| !saved.tag.is_some_and(|t| t.captured_at(site)));
        }
        let lost = callee
            .stack_arguments
            .max(body.function.scratch.min(self.depth()));
        let first_safe = i64::from(self.sp) + i64::from(lost);
        self.words
            .retain(|&offset, _| i64::from(offset) >= first_safe);
        for &(offset, reg) in callee.saves {
            if offset + 4 > self.depth() {
                return Err(Violation::Stack(self.depth()));
            }
            self.save(self.sp + offset as i32, reg, false);
        }
        self.memory =
            self.memory
                .resume(callee, &summary.words, &self.values, &mut outputs, capture);
        for cursor in &mut self.cursors {
            cursor.resume(callee.preserves, &outputs);
        }
        self.values = outputs;
        Ok(())
    }

    fn save(&mut self, at: i32, reg: L, status: bool) {
        let value = self.values.get(&reg);
        let tag = self.memory.tag(reg);
        let bits = self.values.known_bits(&reg);
        if value == RegisterValue::Unknown && tag.is_none() && bits == KnownBits::UNKNOWN {
            self.words.remove(&at);
        } else {
            self.words.insert(
                at,
                Saved {
                    value,
                    status,
                    tag,
                    bits,
                },
            );
        }
    }

    pub(super) fn check_exit(&self, contract: &Contract<'_, L>) -> Result<(), Violation<L>> {
        if self.sp != 0 {
            return Err(Violation::Stack(self.depth()));
        }
        for &(offset, reg) in contract.saves {
            let expected = Saved {
                value: super::identity(reg),
                bits: KnownBits::UNKNOWN,
                status: false,
                tag: None,
            };
            if self.words.get(&(offset as i32)) != Some(&expected) {
                return Err(Violation::Save(offset, reg));
            }
        }
        contract.check_exit(&self.values)
    }

    fn adjust(&mut self, delta: i32) -> Result<(), Violation<L>> {
        let next = self
            .sp
            .checked_add(delta)
            .filter(|&n| n <= 0 && n != i32::MIN && n % 4 == 0)
            .ok_or(Violation::Stack(self.depth()))?;
        if next > self.sp {
            self.words.retain(|&address, _| address >= next);
        }
        self.sp = next;
        Ok(())
    }

    // Stack words are addressed relative to entry SP throughout nested
    // allocations. Decrement before a push, increment after a pop.
    pub(super) fn apply<S: Machine<Location = L>>(
        &mut self,
        step: &PathStep<'_, S>,
        function: &Function<'_, S::Instruction, L>,
        policy: &Policy<'_, L, impl Fn(Store<'_, L>) -> Permit>,
    ) -> Result<(), Violation<L>> {
        super::fields::check::<S>(function.reads, &mut self.live_reads, step, &self.values)?;
        #[cfg(feature = "field-routines")]
        super::field_routines::update::<S>(function, &mut self.pending_update, step, &self.values)?;
        let op = S::frame(step.instruction);
        self.predicate = Predicate::after(self.predicate, step, &self.values);
        let mut after = self.values.after::<S>(step);
        let mut memory = self.memory.after(step, &self.values);
        match op {
            Some(Action::Adjust(delta)) => self.adjust(delta)?,
            Some(Action::Restore(reg)) => {
                let next = self
                    .values
                    .get(&reg)
                    .offset_from(&S::SP)
                    .filter(|&offset| (self.sp..=0).contains(&offset))
                    .ok_or(Violation::Stack(self.depth()))?;
                self.adjust(next - self.sp)?;
            }
            Some(Action::Push(_)) => self.adjust(-4)?,
            Some(Action::Pop(_)) => {}
            _ if step.semantics.may_write::<S>(&S::SP) => {
                return Err(Violation::Stack(self.depth()));
            }
            _ => {}
        }

        for access in &step.semantics.location_accesses {
            let Some(location) = S::memory(&access.location, &self.values) else {
                continue;
            };
            let write = access.kind == AccessKind::Write;
            let invalid = Violation::Stack(self.depth());
            let (displacement, width) = match location {
                Address::Stack {
                    displacement,
                    width,
                } => (displacement, width),
                Address::Alias => return Err(invalid),
                Address::Other => {
                    let span = S::span(&access.location, &self.values);
                    let operand = S::word_operand(step.instruction)
                        .filter(|_| access.occurrence == AccessOccurrence::Always);
                    if write {
                        let store = Store {
                            entry: function.entry,
                            pc: step.point.code_location(),
                            location: &access.location,
                            before: &self.values,
                        };
                        let source = operand.and_then(|r| self.memory.origin(&self.values, r));
                        let fact = policy.admit::<S>(store, span, operand.is_some(), source)?;
                        if let Some(fact) = fact {
                            memory.store(fact.address, fact.source);
                        }
                    } else if let (Some(r), Some(span)) = (operand, span)
                        && span.first().is_multiple_of(4)
                        && span.last() == span.first() | 3
                        && S::initial(&r).is_none()
                    {
                        if memory.contains(span.first()) {
                            memory.load(span.first(), r, &mut after);
                        } else if S::LOAD_ABSOLUTE_LITERAL
                            && let Some(&n) = policy.literals.get(&span.first())
                        {
                            after.set(r, RegisterValue::Constant(u32::from_le_bytes(n)));
                        }
                    }
                    continue;
                }
            };
            if access.occurrence != AccessOccurrence::Always {
                return Err(invalid);
            }
            let Some(Slot { at, tracked }) =
                Slot::checked(self.sp, displacement, width, &function.contract)
            else {
                return Err(invalid);
            };
            let word = match (write, &op) {
                (true, Some(Action::Push(reg)))
                | (false, Some(Action::Pop(reg)))
                | (_, Some(Action::Word(reg)))
                    if width == 4 =>
                {
                    *reg
                }
                #[cfg(any(feature = "psx-r3000a-core", feature = "allegrex-core"))]
                (_, Some(Action::Part)) if width < 4 => {
                    if write {
                        self.words.remove(&(at & !3));
                    }
                    continue;
                }
                _ => return Err(invalid),
            };
            if write {
                if tracked {
                    self.save(at, word, S::status(word));
                }
            } else if S::initial(&word).is_none() {
                // The ready-path policy bars use of a delayed load until
                // settled. No value is taken from incoming argument memory.
                let saved = self
                    .words
                    .get(&at)
                    .filter(|saved| saved.status == S::status(word));
                if let Some(s) = saved {
                    after.restore(word, s.value, s.bits);
                } else {
                    after.set(word, RegisterValue::Unknown);
                }
                memory.restore(word, saved.and_then(|s| s.tag));
            }
        }
        // A pending load is inaccessible until the readiness check has
        // passed. Its unsigned width then holds without knowing memory.
        if let Some((dest, max)) = S::unsigned_load(step.instruction) {
            after.set(dest, RegisterValue::UnsignedRange { min: 0, max });
        }
        if let Some((dest, value)) = S::literal(
            step.instruction,
            step.point,
            step.semantics,
            &policy.literals,
        ) {
            after.set(dest, RegisterValue::Constant(value));
        }
        if matches!(op, Some(Action::Pop(_))) {
            self.adjust(4)?;
        }
        after.set(
            S::SP,
            RegisterValue::EntryOffset {
                base: S::SP,
                offset: self.sp,
            },
        );
        for cursor in &mut self.cursors {
            cursor.advance(step, &after);
        }
        self.values = after;
        self.memory = memory;
        Ok(())
    }
}
