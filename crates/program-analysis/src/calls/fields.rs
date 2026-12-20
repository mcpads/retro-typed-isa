//! Entry-relative word loads, named consumers and straight-line updates.

use super::{Function, Machine, RegisterValue, RegisterValues, Violation, architecture::Address};
use std::collections::BTreeSet;
use typed_isa_core::{AccessKind, AccessOccurrence, ControlAction, LocatedPoint, PathStep};

/// Require a 32-bit load from an aligned field of a valid entry object.
/// Supports PSX LW and SuperH register, displacement and R0-indexed MOV.L.
/// The caller establishes object validity, alignment and field layout.
///
/// Every arrival at a named use must read the same register with this
/// definition still live. This does not prove the field's contents, its
/// last writer or that the use executes on every invocation.
#[derive(Debug, Clone, Copy)]
pub struct FieldRead<'a, L> {
    /// Unique instruction address of the load.
    pub site: u32,
    /// General register holding the object pointer on function entry.
    pub base: L,
    /// Signed byte displacement from that pointer, a multiple of four.
    pub offset: i32,
    /// Register receiving the word. This may also be the address register.
    pub destination: L,
    /// Nonempty list of distinct instruction addresses that consume the word
    /// before a register overwrite or a returning call.
    pub uses: &'a [u32],
}

/// From a declared [FieldRead] through a store to the same object field.
/// Intervening instructions must be NOPs, non-trapping immediate additions
/// to the loaded register or SuperH tests of it that only write T.
/// No side entry, delay slot or overlapping update
/// is admitted. Store authorization and load readiness are still required.
#[derive(Debug, Clone, Copy)]
pub struct FieldUpdate {
    /// Site of the corresponding [FieldRead].
    pub load: u32,
    /// Site of the full-word store from the same register.
    pub store: u32,
    /// Expected change modulo 2^32.
    pub delta: i32,
}

pub(super) fn valid<S: Machine>(
    reads: &[FieldRead<'_, S::Location>],
    updates: &[FieldUpdate],
    domain: &[S::Location],
    owns: impl Fn(u32) -> bool,
) -> bool {
    let gpr = |l| domain.contains(&l) && l != S::SP && l != S::LINK && S::entry_base(&l);
    reads.iter().enumerate().all(|(i, r)| {
        owns(r.site)
            && !reads[..i].iter().any(|other| other.site == r.site)
            && gpr(r.base)
            && gpr(r.destination)
            && r.offset % 4 == 0
            && !r.uses.is_empty()
            && r.uses
                .iter()
                .enumerate()
                .all(|(j, &pc)| pc != r.site && owns(pc) && !r.uses[..j].contains(&pc))
    }) && updates.iter().enumerate().all(|(i, u)| {
        u.load < u.store
            && reads.iter().any(|r| r.site == u.load)
            && owns(u.store)
            && updates[..i]
                .iter()
                .all(|p| p.store < u.load || u.store < p.load)
    })
}

#[cfg(any(feature = "sh2", feature = "sh4"))]
pub(super) fn address<L: Eq + Copy>(
    terms: crate::superh::Address<L>,
    values: &RegisterValues<L>,
) -> Option<RegisterValue<L>> {
    use crate::superh::Address::*;
    match terms {
        Base(base, offset) => Some(values.get(&base).add_signed(offset)),
        Sum(a, b) => Some(values.get(&a).plus(values.get(&b))),
        Literal(_) => None,
    }
}

pub(super) fn required<S: Machine>(
    step: &PathStep<'_, S>,
    reg: S::Location,
    kind: AccessKind,
) -> bool {
    step.semantics
        .location_accesses
        .iter()
        .any(|a| a.location == reg && a.kind == kind && a.occurrence == AccessOccurrence::Always)
}

fn address_at<S: Machine>(
    step: &PathStep<'_, S>,
    values: &RegisterValues<S::Location>,
    reg: S::Location,
    kind: AccessKind,
) -> Option<RegisterValue<S::Location>> {
    step.semantics.location_accesses.iter().find_map(|a| {
        if a.kind != kind
            || a.occurrence != AccessOccurrence::Always
            || !matches!(S::memory(&a.location, values), Some(Address::Other))
        {
            return None;
        }
        S::field_address(step.instruction, reg, &a.location, values)
    })
}

pub(super) fn check<S: Machine>(
    reads: &[FieldRead<'_, S::Location>],
    live: &mut BTreeSet<u32>,
    step: &PathStep<'_, S>,
    values: &RegisterValues<S::Location>,
) -> Result<(), Violation<S::Location>> {
    let pc = step.point.code_location();
    for r in reads {
        // Check the input before invalidating it, including on read/modify/write.
        if r.uses.contains(&pc)
            && !(live.contains(&r.site) && required(step, r.destination, AccessKind::Read))
        {
            return Err(Violation::FieldUse(pc, r.destination, r.site));
        }
        if pc == r.site {
            let actual = address_at(step, values, r.destination, AccessKind::Read);
            if !required(step, r.destination, AccessKind::Write)
                || actual.as_ref().and_then(|v| v.offset_from(&r.base)) != Some(r.offset)
            {
                return Err(Violation::Field(
                    pc,
                    r.destination,
                    r.base,
                    r.offset,
                    actual,
                ));
            }
            live.insert(pc);
        } else if step.semantics.may_write::<S>(&r.destination)
            || S::delayed(step.instruction) == Some(r.destination)
        {
            live.remove(&r.site);
        }
    }
    Ok(())
}

pub(super) fn test_only<S: Machine>(step: &PathStep<'_, S>, reg: S::Location) -> bool {
    let Some(flag) = S::TEST_FLAG else {
        return false;
    };
    required(step, reg, AccessKind::Read)
        && required(step, flag, AccessKind::Write)
        && step
            .semantics
            .location_accesses
            .iter()
            .all(|a| match a.kind {
                AccessKind::Read => S::entry_base(&a.location),
                AccessKind::Write => a.location == flag,
            })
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
