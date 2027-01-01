//! Numeric register snapshots and the bit facts a numeric join loses.
use super::{KnownBits, RegisterValue};
use crate::{RegisterProfile, writes};
use typed_isa_core::{PathAction, PathStep, StorageRelation};

/// Snapshot of the requested registers at one step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterValues<L> {
    pub(crate) entries: Vec<(L, RegisterValue<L>)>,
    // Only projections stronger than the corresponding numeric fact.
    // Never use these as entry identities, addresses or return proofs.
    extra: Vec<(L, KnownBits)>,
}

impl<L: Clone + Eq> RegisterValues<L> {
    pub(crate) fn new(entries: Vec<(L, RegisterValue<L>)>) -> Self {
        Self {
            entries,
            extra: Vec::new(),
        }
    }

    fn projection(extra: &[(L, KnownBits)], location: &L, value: &RegisterValue<L>) -> KnownBits {
        extra
            .iter()
            .find(|(l, _)| l == location)
            .map_or_else(|| value.known_bits(), |(_, bits)| *bits)
    }

    /// Bits proved on every path. This can be stronger than applying
    /// [RegisterValue::known_bits] to the joined interval returned by
    /// [Self::get]. An untracked register has no known bits.
    pub fn known_bits(&self, location: &L) -> KnownBits {
        self.entries
            .iter()
            .find(|(l, _)| l == location)
            .map_or(KnownBits::UNKNOWN, |(_, v)| {
                Self::projection(&self.extra, location, v)
            })
    }

    /// Untracked locations return [RegisterValue::Unknown].
    pub fn get(&self, location: &L) -> RegisterValue<L> {
        self.entries
            .iter()
            .find(|(l, _)| l == location)
            .map_or(RegisterValue::Unknown, |(_, value)| value.clone())
    }

    pub(super) fn join(&self, other: &Self) -> Self {
        let mut joined = self.clone();
        joined.join_with(
            other,
            |a, b| if a == b { a } else { RegisterValue::Unknown },
        );
        joined
    }

    // All snapshots in one analysis use the same ordered register list.
    // Compute bit agreement before an interval join can widen either side.
    pub(crate) fn join_with(
        &mut self,
        other: &Self,
        merge: impl Fn(RegisterValue<L>, RegisterValue<L>) -> RegisterValue<L>,
    ) {
        let old = std::mem::take(&mut self.extra);
        for ((l, value), (_, incoming)) in self.entries.iter_mut().zip(&other.entries) {
            if old.is_empty() && other.extra.is_empty() && value == incoming {
                continue;
            }
            let bits =
                Self::projection(&old, l, value).join(Self::projection(&other.extra, l, incoming));
            *value = merge(value.clone(), incoming.clone());
            if bits != value.known_bits() {
                self.extra.push((l.clone(), bits));
            }
        }
    }

    // The callback sees the slot result. At the resume point only
    // architectural constants survive an opaque call.
    pub(super) fn finish_step<S: RegisterProfile<Location = L>>(&mut self, action: PathAction) {
        if action == PathAction::ResumeCall {
            self.extra.clear();
            for (location, value) in &mut self.entries {
                *value = S::initial(location).into();
            }
        }
    }

    pub(crate) fn after<S: RegisterProfile<Location = L>>(&self, step: &PathStep<'_, S>) -> Self {
        self.transfer::<S>(step.instruction, step.point, step.semantics)
    }

    pub(crate) fn transfer<S: RegisterProfile<Location = L>>(
        &self,
        instruction: &S::Instruction,
        point: &S::AnalysisPoint,
        semantics: &typed_isa_core::ProfileSemantics<S>,
    ) -> Self {
        let mut result = Self::new(self.entries.clone());
        let delayed = S::delayed(instruction);
        for (location, value) in &mut result.entries {
            let effects = writes::<S>(semantics, location);
            if delayed
                .as_ref()
                .is_some_and(|l| S::storage_relation(l, location) != StorageRelation::Disjoint)
            {
                *value = RegisterValue::Unknown;
            } else if let Some(overlap) = effects.overlap {
                *value = overlap
                    .constant::<S>(instruction, point, location, semantics, |l| {
                        self.get(l).constant()
                    })
                    .into();
            } else if effects.possible {
                *value = RegisterValue::Unknown;
            } else if effects.exact {
                *value = S::value(instruction, point, location, |l| self.get(l));
                if !self.extra.is_empty()
                    && value.constant().is_none()
                    && let Some(source) = copied_input::<S>(instruction, point, location)
                    && let Some((_, bits)) = self.extra.iter().find(|(r, _)| *r == source)
                {
                    result.extra.push((location.clone(), *bits));
                }
            } else if let Some((_, bits)) = self.extra.iter().find(|(r, _)| r == location) {
                result.extra.push((location.clone(), *bits));
            }
        }
        result
    }
}

// Only an unconditional whole-register write may inherit a fact.
// Fresh symbolic input identities separate an actual copy from an
// arithmetic coincidence on the current numeric values.
pub(crate) fn copied_input<S: RegisterProfile>(
    instruction: &S::Instruction,
    point: &S::AnalysisPoint,
    dest: &S::Location,
) -> Option<S::Location> {
    match S::value(instruction, point, dest, |r| RegisterValue::EntryOffset {
        base: r.clone(),
        offset: 0,
    }) {
        RegisterValue::EntryOffset { base, offset: 0 } => Some(base),
        _ => None,
    }
}

// Word calls can supply additional checked register and stack identities.
#[cfg(any(
    feature = "psx-r3000a-core",
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "allegrex-core"
))]
impl<L: Copy + Eq> RegisterValues<L> {
    pub(crate) fn set(&mut self, l: L, value: RegisterValue<L>) {
        self.extra.retain(|(r, _)| *r != l);
        self.entries.iter_mut().find(|(r, _)| *r == l).unwrap().1 = value;
    }

    pub(crate) fn restore(&mut self, l: L, value: RegisterValue<L>, bits: KnownBits) {
        self.set(l, value);
        if bits != value.known_bits() {
            self.extra.push((l, bits));
        }
    }

    pub(crate) fn operands<S: RegisterProfile<Location = L>>(
        &self,
        step: &PathStep<'_, S>,
    ) -> Self {
        // A typical instruction reads very few of the registers.
        // Keep no capacity for the unrelated entries in this long-lived map.
        let reads = |l: &L| step.semantics.may_read::<S>(l);
        Self {
            entries: self
                .entries
                .iter()
                .filter(|(l, _)| reads(l))
                .copied()
                .collect(),
            extra: self
                .extra
                .iter()
                .filter(|(l, _)| reads(l))
                .copied()
                .collect(),
        }
    }

    // Prepare the bit projections before the numeric results are assigned.
    // Return expressions read the inputs in parallel. Never forward
    // facts from an earlier result assigned to the same register.
    pub(crate) fn returning(&self, preserves: &[L], returns: &[(L, RegisterValue<L>)]) -> Self {
        let mut outputs = Self::new(self.entries.clone());
        if !self.extra.is_empty() {
            outputs
                .extra
                .extend(Self::returned_bits(&self.extra, preserves, returns));
        }
        outputs
    }

    pub(super) fn returned_bits<'a>(
        inputs: &'a [(L, KnownBits)],
        preserves: &'a [L],
        returns: &'a [(L, RegisterValue<L>)],
    ) -> impl Iterator<Item = (L, KnownBits)> + 'a {
        let kept = inputs
            .iter()
            .copied()
            .filter(|(l, _)| preserves.contains(l));
        let copies = returns.iter().filter_map(|&(dest, result)| {
            let RegisterValue::EntryOffset { base, offset: 0 } = result else {
                return None;
            };
            inputs
                .iter()
                .find(|(src, _)| *src == base)
                .map(|(_, bits)| (dest, *bits))
        });
        kept.chain(copies)
    }
}
