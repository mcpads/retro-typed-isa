use super::{
    Bounds, Contract, Function, Machine, RegisterValue, RegisterValues, Store, Transfer, Violation,
    architecture::{Action, Address},
};
use std::collections::BTreeMap;
use typed_isa_core::{AccessKind, AccessOccurrence, PathStep};

#[derive(Clone, PartialEq, Eq)]
struct Saved<L> {
    value: RegisterValue<L>,
    // Never use a status save as a full GPR or vice versa.
    status: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Frame<L> {
    pub(super) values: RegisterValues<L>,
    pub(super) transfer: Option<Transfer>,
    sp: i32,
    words: BTreeMap<i32, Saved<L>>,
}

impl<L: Eq + Copy> RegisterValues<L> {
    fn set(&mut self, l: L, value: RegisterValue<L>) {
        self.0.iter_mut().find(|(r, _)| *r == l).unwrap().1 = value;
    }
}

impl<L: Copy + Eq> Frame<L> {
    pub(super) fn new<S: Machine<Location = L>>(domain: &[L], contract: &Contract<'_, L>) -> Self {
        Self {
            values: RegisterValues(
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

    pub(super) fn join(&self, other: &Self, bounds: &Bounds) -> Option<Self> {
        if self.sp != other.sp || self.transfer != other.transfer {
            return None;
        }
        let mut result = self.clone();
        for ((_, value), (_, incoming)) in result.values.0.iter_mut().zip(&other.values.0) {
            *value = bounds.join(*value, *incoming);
        }
        result.words.retain(|offset, saved| {
            let Some(incoming) = other.words.get(offset) else {
                return false;
            };
            if saved.status != incoming.status {
                return false;
            }
            saved.value = bounds.join(saved.value, incoming.value);
            saved.value != RegisterValue::Unknown
        });
        Some(result)
    }

    pub(super) fn resume<S: Machine<Location = L>>(
        &mut self,
        target: u32,
        callee: &Contract<'_, L>,
        scratch: u32,
    ) -> Result<(), Violation<L>> {
        let outputs = callee.apply::<S>(target, &self.values)?;
        let lost = callee.stack_arguments.max(scratch.min(self.depth()));
        let first_safe = i64::from(self.sp) + i64::from(lost);
        self.words
            .retain(|&offset, _| i64::from(offset) >= first_safe);
        for &(offset, reg) in callee.saves {
            if offset + 4 > self.depth() {
                return Err(Violation::Stack(self.depth()));
            }
            self.save(self.sp + offset as i32, reg, false);
        }
        self.values = outputs;
        Ok(())
    }

    fn save(&mut self, at: i32, reg: L, status: bool) {
        let value = self.values.get(&reg);
        if value == RegisterValue::Unknown {
            self.words.remove(&at);
        } else {
            self.words.insert(at, Saved { value, status });
        }
    }

    pub(super) fn check_exit(&self, contract: &Contract<'_, L>) -> Result<(), Violation<L>> {
        if self.sp != 0 {
            return Err(Violation::Stack(self.depth()));
        }
        for &(offset, reg) in contract.saves {
            let expected = Saved {
                value: super::identity(reg),
                status: false,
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
        literals: &BTreeMap<u32, u32>,
        allow: &impl Fn(Store<'_, L>) -> bool,
    ) -> Result<(), Violation<L>> {
        let op = S::frame(step.instruction);
        let mut after = self.values.after::<S>(step);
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
                } => (displacement, i32::from(width)),
                Address::Alias => return Err(invalid),
                Address::Other => {
                    if write
                        && !allow(Store {
                            entry: function.entry,
                            pc: *step.point,
                            location: &access.location,
                            before: &self.values,
                        })
                    {
                        return Err(Violation::Store(access.location));
                    }
                    continue;
                }
            };
            let Some(end) = displacement.checked_add(width) else {
                return Err(invalid);
            };
            if !matches!(width, 1 | 2 | 4)
                || displacement < 0
                || displacement % width != 0
                || access.occurrence != AccessOccurrence::Always
            {
                return Err(invalid);
            }
            let at = self.sp + displacement;
            let output = at >= 0
                && function
                    .contract
                    .saves
                    .iter()
                    .any(|&(offset, _)| offset == (at as u32 & !3));
            if !output && end as u32 > self.depth() + function.contract.stack_arguments {
                return Err(invalid);
            }
            let word = match (write, &op) {
                (true, Some(Action::Push(reg)))
                | (false, Some(Action::Pop(reg)))
                | (_, Some(Action::Word(reg)))
                    if width == 4 =>
                {
                    *reg
                }
                (_, Some(Action::Part)) if width < 4 => {
                    if write {
                        self.words.remove(&(at & !3));
                    }
                    continue;
                }
                _ => return Err(invalid),
            };
            if write {
                if at < 0 || output {
                    self.save(at, word, S::status(word));
                }
            } else if S::initial(&word).is_none() {
                // The ready-path policy bars use of a delayed load until
                // settled. No value is taken from incoming argument memory.
                let value = self
                    .words
                    .get(&at)
                    .filter(|saved| saved.status == S::status(word))
                    .map_or(RegisterValue::Unknown, |saved| saved.value);
                after.set(word, value);
            }
        }
        // A pending load is inaccessible until the readiness check has
        // passed. Its unsigned width then holds without knowing memory.
        if let Some((dest, max)) = S::unsigned_load(step.instruction) {
            after.set(dest, RegisterValue::UnsignedRange { min: 0, max });
        }
        if let Some((dest, address)) = S::literal(step.instruction, *step.point)
            && let Some(&value) = literals.get(&address)
        {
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
        self.values = after;
        Ok(())
    }
}
