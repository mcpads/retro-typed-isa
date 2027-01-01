//! Entry-relative word loads and their named consumers.

use super::{Machine, RegisterValue, RegisterValues, Violation, architecture::Address};
use std::collections::BTreeSet;
use typed_isa_core::{AccessKind, AccessOccurrence, LocatedPoint, PathStep};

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

#[cfg(feature = "field-routines")]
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
    })
}

#[cfg(any(feature = "sh2-core", feature = "sh4-core"))]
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

pub(super) fn address_at<S: Machine>(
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

#[cfg(feature = "field-routines")]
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
