//! Evaluate every incoming alternative under the same caller-supplied
//! address context. Certificates reuse the resolver with their own rows.
use super::GuardedAnalysis;
use crate::{
    ByteSpan, RegisterAnalysis, choices,
    memory::{MemoryProfile, Operand, Policy, Violation},
};
use std::hash::Hash;
use typed_isa_core::LocatedPoint;

pub(crate) trait Resolve<S: MemoryProfile>: Copy {
    fn operands<'a>(
        self,
        base: &'a RegisterAnalysis<S>,
        index: usize,
        read: impl Fn(&S::Location) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, S::Location>>>;
}

#[derive(Clone, Copy)]
pub(super) struct Logical;

impl<S: MemoryProfile> Resolve<S> for Logical {
    fn operands<'a>(
        self,
        base: &'a RegisterAnalysis<S>,
        index: usize,
        read: impl Fn(&S::Location) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, S::Location>>> {
        S::operands_with(base, index, read)
    }
}

impl<S: MemoryProfile> GuardedAnalysis<'_, S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Distinct lists of memory operands on executing paths. Outer emptiness
    /// means there is no executing path. An empty inner list means an
    /// executing instruction with no memory accesses. None indicates a
    /// missing inventory or index. Unknown addresses remain explicit.
    /// [`MAX_ALTERNATIVES`](crate::MAX_ALTERNATIVES) limits each incoming assignment separately.
    /// The combined inventory retains all their alternatives.
    pub fn memory_cases(&self, index: usize) -> Option<Vec<Vec<Operand<'_, S::Location>>>> {
        self.cases_in(index, Logical)
    }

    pub(crate) fn cases_in(
        &self,
        index: usize,
        context: impl Resolve<S>,
    ) -> Option<Vec<Vec<Operand<'_, S::Location>>>> {
        let point = self.points.get(index)?;
        let mut cases = Vec::new();
        for row in &point.before {
            let flags = row.key.flags;
            if point.executing & (1 << flags) == 0 {
                continue;
            }
            let resolve = |read: &dyn Fn(&S::Location) -> Option<u32>| {
                context.operands(self.base, index, |l| {
                    (self.flag_value)(flags, l).or_else(|| read(l))
                })
            };
            let operands =
                choices::cases(&self.base.locations, |j| row.values[j].numbers(), resolve)
                    .unwrap_or_else(|| {
                        vec![resolve(&|l| {
                            let j = self.base.locations.iter().position(|x| x == l)?;
                            row.values[j].value.constant
                        })]
                    });
            for candidate in operands {
                let list = candidate?;
                if !cases.contains(&list) {
                    cases.push(list);
                }
            }
        }
        Some(cases)
    }

    /// Apply the ordinary operand permissions to every executing alternative.
    /// Opaque exits, aliases, memory contents and devices require separate
    /// evidence, as for [RegisterAnalysis::verify_memory].
    pub fn verify_memory(&self, policy: &Policy<'_>) -> Result<(), Violation> {
        self.verify_memory_with(policy, |_, _, _| Ok(()))
    }

    pub(crate) fn verify_memory_with<E: From<Violation>>(
        &self,
        policy: &Policy<'_>,
        check_write: impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<(), E> {
        self.verify_in(Logical, policy, check_write)
    }

    pub(crate) fn verify_in<E: From<Violation>>(
        &self,
        context: impl Resolve<S>,
        policy: &Policy<'_>,
        mut check_write: impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<(), E> {
        for index in 0..self.points.len() {
            let input = self
                .base
                .graph()
                .input_index(index)
                .expect("graph instruction");
            for list in self
                .cases_in(index, context)
                .ok_or(Violation::Missing { input })?
            {
                policy.check_operands(input, &list, &mut check_write)?;
            }
        }
        Ok(())
    }
}
