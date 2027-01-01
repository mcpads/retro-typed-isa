//! Optional sequence contracts on top of the entry-relative load checks.
use super::{
    ComparisonRoutes, FieldRead, FieldRoutes, FieldUpdate, Function, Machine, RegisterValues,
    Violation,
    fields::{address_at, required, test_only},
};
use typed_isa_core::{AccessKind, ControlAction, LocatedPoint, PathStep};

#[derive(Clone, Default)]
pub(super) struct Claims<'a> {
    pub(super) updates: &'a [FieldUpdate],
    pub(super) routes: &'a [FieldRoutes<'a>],
    pub(super) comparisons: &'a [ComparisonRoutes],
}

impl Claims<'_> {
    pub(super) fn is_empty(&self) -> bool {
        self.updates.is_empty() && self.routes.is_empty() && self.comparisons.is_empty()
    }

    pub(super) fn valid_updates<L>(
        &self,
        reads: &[FieldRead<'_, L>],
        owns: impl Fn(u32) -> bool,
    ) -> bool {
        self.updates.iter().enumerate().all(|(i, u)| {
            u.load < u.store
                && reads.iter().any(|r| r.site == u.load)
                && owns(u.store)
                && self.updates[..i]
                    .iter()
                    .all(|p| p.store < u.load || u.store < p.load)
        })
    }
}

pub(super) fn update<S: Machine>(
    function: &Function<'_, S::Instruction, S::Location>,
    pending: &mut Option<(u32, i32)>,
    step: &PathStep<'_, S>,
    values: &RegisterValues<S::Location>,
) -> Result<(), Violation<S::Location>> {
    let pc = step.point.code_location();
    let error = |why| Violation::FieldUpdate(pc, why);
    let Some(u) = function
        .claims
        .updates
        .iter()
        .find(|u| (u.load..=u.store).contains(&pc))
    else {
        return if pending.is_none() {
            Ok(())
        } else {
            Err(error("left interval early"))
        };
    };
    if step.slot_owner.is_some() {
        return Err(error("delay slot"));
    }
    let flow = &step.semantics.control_flow;
    if !matches!(flow.action, ControlAction::Continue)
        || flow.delay_slot.is_some()
        || flow.fallthrough.map(|p| p.code_location()) != pc.checked_add(S::WIDTH)
    {
        return Err(error("expected straight-line code"));
    }
    if pc == u.load {
        // check() has established both the load address and its destination.
        *pending = Some((pc, 0));
        return Ok(());
    }
    let Some((load, delta)) = pending.take().filter(|(site, _)| *site == u.load) else {
        return Err(error("entry without load"));
    };
    let r = function
        .reads
        .iter()
        .find(|r| r.site == load)
        .ok_or(error("undeclared load"))?;
    if pc != u.store {
        let add = S::field_delta(step.instruction, r.destination)
            .or_else(|| test_only(step, r.destination).then_some(0))
            .ok_or(error(
                "expected an in-place immediate add, register test or NOP",
            ))?;
        *pending = Some((load, delta.wrapping_add(add)));
        return Ok(());
    }
    let target = address_at(step, values, r.destination, AccessKind::Write);
    if !required(step, r.destination, AccessKind::Read)
        || target.as_ref().and_then(|v| v.offset_from(&r.base)) != Some(r.offset)
    {
        return Err(error(
            "expected a word store from the loaded register to the same field",
        ));
    }
    if delta != u.delta {
        return Err(Violation::FieldDelta(pc, u.delta, delta));
    }
    Ok(())
}
