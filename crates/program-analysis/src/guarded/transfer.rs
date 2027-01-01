use super::{Arrival, Guard, join, tracked};
use crate::{RegisterAnalysis, Tracked, choices};
use std::hash::Hash;
use typed_isa_core::LocatedPoint;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Route {
    pub(super) flags: u32,
    pub(super) taken: Option<bool>,
}

// Each flag producer gets the combinations of register values it actually
// reads. CPX #7 at X in {3, 7} separates those X values even if they
// joined earlier under the same incoming flags. Compute every register
// write from that same input, before joining by outgoing assignment.
pub(super) fn step<S: Guard>(
    base: &RegisterAnalysis<S>,
    index: usize,
    row: &Arrival,
    execute: bool,
    conditional: bool,
) -> Vec<(Vec<Tracked>, Route)>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    let flags = row.key.flags;
    if !execute {
        return vec![(
            row.values.clone(),
            Route {
                flags: 1 << flags,
                taken: conditional.then_some(false),
            },
        )];
    }
    let item = &base.graph().facts().instructions()[index];
    let ins = &base.instructions[index];
    let effects = |read: &dyn Fn(&S::Location) -> Option<u32>| {
        let incoming = |l: &S::Location| S::flag_value(flags, l).or_else(|| read(l));
        Route {
            flags: S::next_flags(ins, &item.point, &item.semantics, flags, incoming),
            taken: if conditional {
                S::branch_at(ins, &item.point, flags, incoming)
            } else {
                None
            },
        }
    };
    let alternatives = choices::cases_with_bindings(
        &base.locations,
        |j| row.values[j].numbers(),
        effects,
        |route, bindings| (route, bindings),
    )
    .unwrap_or_else(|| {
        // An overflowing product loses the split completely. Evaluate
        // unknowns with the original unsplit state, never a sample.
        let route = effects(&|l| {
            let j = base.locations.iter().position(|x| x == l)?;
            row.values[j].value.constant
        });
        vec![(route, Vec::new())]
    });

    let mut results: Vec<(Vec<Tracked>, Route)> = Vec::new();
    for (route, bindings) in alternatives {
        let output = write_registers(base, index, row, &bindings);
        if let Some((known, _)) = results.iter_mut().find(|(_, m)| *m == route) {
            join(known, &output);
        } else {
            results.push((output, route));
        }
    }
    results
}

fn write_registers<S: Guard>(
    base: &RegisterAnalysis<S>,
    index: usize,
    row: &Arrival,
    bindings: &[(usize, u32)],
) -> Vec<Tracked>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    let flags = row.key.flags;
    let mut output = row.values.clone();
    for &(j, value) in bindings {
        output[j] = tracked(Some(value));
    }
    let source = |j: usize| {
        bindings
            .iter()
            .find(|(k, _)| *k == j)
            .map(|(_, value)| std::slice::from_ref(value))
            .or_else(|| row.values[j].numbers())
    };
    let incoming = |l: &S::Location| {
        let j = base.locations.iter().position(|x| x == l)?;
        let [n] = source(j)? else { return None };
        Some(*n)
    };
    let item = &base.graph().facts().instructions()[index];
    let ins = &base.instructions[index];
    for (j, (location, dest)) in base.locations.iter().zip(&mut output).enumerate() {
        // PSX memory and coprocessor data are unknown. Apply a previous
        // result only after computing every source from the visible state.
        if row.settling.contains(&j) {
            *dest = tracked(None);
            continue;
        }
        if base.delayed_write(index) == Some(location) {
            continue;
        }
        // Assignment bits are installed in the caller. Writes to any
        // overlapping wider view still invalidate or update it here.
        if S::flag_value(flags, location).is_some() || !item.semantics.may_write::<S>(location) {
            continue;
        }
        let write = |read: &dyn Fn(&S::Location) -> Option<u32>| {
            S::written(ins, &item.point, &item.semantics, flags, location, |l| {
                S::flag_value(flags, l).or_else(|| read(l))
            })
        };
        let mut value = tracked(write(&incoming));
        value.refine(&base.locations, source, |read| (write(read).into(), None));
        if value.numbers().is_none() {
            // An ordinary graph result holds on *all* paths, including
            // this subset. This also preserves declared immutable loads.
            value = base.after[index][j].as_ref().clone();
            value.value.definitions.clear();
        }
        *dest = value;
    }
    output
}
