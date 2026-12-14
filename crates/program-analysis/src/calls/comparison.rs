//! A narrow interval refinement for an adjacent test and conditional
//! branch. Keep both edges, including the one that terminates a loop.

use super::{Machine, RegisterValue, RegisterValues};
use typed_isa_core::{ControlAction, ControlTarget, LocatedPoint, PathStep};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Comparison<L> {
    pub(super) source: L,
    pub(super) flag: L,
    pub(super) limit: u32,
    pub(super) signed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Predicate<L> {
    Compared(Comparison<L>),
    Taken {
        slot: u32,
        target: u32,
        reg: L,
        limit: u32,
    },
}

impl<L: Copy + Eq> Predicate<L> {
    pub(super) fn after<S: Machine<Location = L>>(
        prior: Option<Self>,
        step: &PathStep<'_, S>,
        values: &RegisterValues<L>,
    ) -> Option<Self> {
        if let Some(Self::Taken { slot, reg, .. }) = prior
            && slot == step.point.code_location()
            && step.slot_owner.is_some()
            && !step.semantics.may_write::<S>(&reg)
            && S::delayed(step.instruction) != Some(reg)
        {
            // The slot can reuse the flag. It cannot replace the tested value.
            return prior;
        }
        let flow = &step.semantics.control_flow;
        if let Some(Self::Compared(test)) = prior
            && S::branches_on_set(step.instruction, test.flag)
            && let ControlAction::Transfer {
                target: ControlTarget::Direct(target),
            } = flow.action
            && let Some(slot) = &flow.delay_slot
            && flow.fallthrough.is_some_and(|other| other != target)
        {
            return Some(Self::Taken {
                slot: slot.point.code_location(),
                target: target.code_location(),
                reg: test.source,
                limit: test.limit,
            });
        }
        let test = S::comparison(step.instruction, Some(values))?;
        let range = values.get(&test.source).unsigned_range()?;
        (!test.signed || *range.end() <= i32::MAX as u32).then_some(Self::Compared(test))
    }

    pub(super) fn edge(
        source: u32,
        dest: u32,
        pending: &mut Option<Self>,
        values: &mut RegisterValues<L>,
    ) {
        let Some(Self::Taken {
            slot,
            target,
            reg,
            limit,
        }) = *pending
        else {
            return;
        };
        if source != slot {
            return;
        }
        *pending = None;
        if dest != target {
            return;
        }
        let Some(range) = values.get(&reg).unsigned_range() else {
            return;
        };
        let max = (*range.end()).min(limit - 1);
        // Keep a nonempty conservative interval even on an infeasible
        // edge. Saturating both endpoints preserves inclusion at joins.
        let min = (*range.start()).min(max);
        values.set(
            reg,
            if min == max {
                RegisterValue::Constant(min)
            } else {
                RegisterValue::UnsignedRange { min, max }
            },
        );
    }
}
