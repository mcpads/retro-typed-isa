use super::{Arrival, Guard, join, tracked};
use crate::{RegisterAnalysis, Tracked, choices};
use std::hash::Hash;
use typed_isa_core::LocatedPoint;

// Each flag producer gets the combinations of register values it actually
// reads. CPX #7 at X in {3, 7} separates those X values even if they
// joined earlier under the same incoming flags. Compute every register
// write from that same input, before joining by outgoing assignment.
pub(super) fn step<S: Guard>(
    base: &RegisterAnalysis<S>,
    index: usize,
    row: &Arrival,
    execute: bool,
) -> Vec<(Vec<Tracked>, u16)>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    let flags = row.key.flags;
    if !execute {
        return vec![(row.values.clone(), 1 << flags)];
    }
    let item = &base.graph().facts().instructions()[index];
    let ins = &base.instructions[index];
    let effects = |read: &dyn Fn(&S::Location) -> Option<u32>| {
        S::next_flags(ins, &item.point, &item.semantics, flags, |l| {
            S::flag_value(flags, l).or_else(|| read(l))
        })
    };
    let alternatives = choices::cases_with_bindings(
        &base.locations,
        |j| row.values[j].numbers(),
        effects,
        |mask, bindings| (mask, bindings),
    )
    .unwrap_or_else(|| {
        // An overflowing product loses the split completely. Evaluate
        // unknowns with the original unsplit state, never a sample.
        let mask = effects(&|l| {
            let j = base.locations.iter().position(|x| x == l)?;
            row.values[j].value.constant
        });
        vec![(mask, Vec::new())]
    });

    let mut results: Vec<(Vec<Tracked>, u16)> = Vec::new();
    for (mask, bindings) in alternatives {
        let output = write_registers(base, index, row, &bindings);
        if let Some((known, _)) = results.iter_mut().find(|(_, m)| *m == mask) {
            join(known, &output);
        } else {
            results.push((output, mask));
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
            value = base.after[index][j].clone();
            value.value.definitions.clear();
        }
        *dest = value;
    }
    output
}
