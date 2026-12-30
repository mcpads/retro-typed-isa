//! Worklist for constructing a proposal. No solver state or widening
//! history is needed by the independent certificate checker.
use super::{
    Graph, Guard, GuardedPageCertificate, GuardedPageState, HuC6280, Instruction, Values, cell,
    value,
};
use crate::MAX_ALTERNATIVES;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use typed_isa_core::AccessKind;

// One bucket per control assignment. Widen only after reaching the
// tuple limit. Thereafter at most twelve constants can be lost.
enum Bucket {
    Precise(BTreeSet<Values>),
    Wide(Values),
}

impl Default for Bucket {
    fn default() -> Self {
        Self::Precise(BTreeSet::new())
    }
}

pub(super) fn widen(old: &mut Values, new: &Values) -> bool {
    let mut changed = false;
    for (x, y) in old.iter_mut().zip(new) {
        if x.is_some() && x != y {
            *x = None;
            changed = true;
        }
    }
    changed
}

impl Bucket {
    fn arrive(&mut self, values: Values) -> Option<Values> {
        match self {
            Self::Wide(current) => widen(current, &values).then_some(*current),
            Self::Precise(rows) => {
                if !rows.insert(values) {
                    return None;
                }
                if rows.len() <= MAX_ALTERNATIVES {
                    return Some(values);
                }
                let mut common = values;
                for row in rows.iter() {
                    widen(&mut common, row);
                }
                *self = Self::Wide(common);
                Some(common)
            }
        }
    }

    fn current(&self, values: &Values) -> bool {
        match self {
            Self::Precise(_) => true,
            Self::Wide(common) => common == values,
        }
    }
}

type Point = BTreeMap<u8, Bucket>;

fn export(point: Point) -> Vec<GuardedPageState> {
    let mut result = Vec::new();
    for (flags, bucket) in point {
        let row = |values| GuardedPageState { flags, values };
        match bucket {
            Bucket::Precise(exact) => result.extend(exact.into_iter().map(row)),
            Bucket::Wide(common) => result.push(row(common)),
        }
    }
    result
}

pub(super) fn infer(
    graph: &Graph,
    code: &[(u16, Instruction)],
    entry: Values,
) -> GuardedPageCertificate {
    let items = graph.facts().instructions();
    let mut points: Vec<_> = items.iter().map(|_| Point::new()).collect();
    let mut queue = VecDeque::new();
    for flags in 0..16 {
        points[0].entry(flags).or_default().arrive(entry);
        queue.push_back((0, flags, entry));
    }
    while let Some((index, flags, values)) = queue.pop_front() {
        if !points[index][&flags].current(&values) {
            continue; // A widened row replaces this pending obligation.
        }
        let item = &items[index];
        let op = &code[graph.input_index(index).expect("graph instruction")].1;
        let facts = &item.semantics;
        let read = |l: &_| value(&values, l);
        let next = HuC6280::next_flags(op, &item.point, facts, flags, read);
        let mut out = values;
        // Even exchanges and multi-page TAM read only the incoming row.
        for access in &facts.location_accesses {
            if access.kind == AccessKind::Write
                && let Some(i) = cell(&access.location)
            {
                out[i] = HuC6280::written(op, &item.point, facts, flags, &access.location, read)
                    .and_then(|n| u8::try_from(n).ok());
            }
        }
        let flow = &facts.control_flow;
        let selected = match HuC6280::taken(op, flags) {
            Some(true) => flow.action.direct_transfer().map(|(p, _)| p),
            Some(false) => flow.fallthrough.as_ref(),
            None => None,
        };
        for &dest in graph.successors(index).expect("graph instruction") {
            if selected.is_some_and(|p| *p != items[dest].point) {
                continue;
            }
            for f in 0..16 {
                if next & (1 << f) != 0
                    && let Some(row) = points[dest].entry(f).or_default().arrive(out)
                {
                    queue.push_back((dest, f, row));
                }
            }
        }
    }
    GuardedPageCertificate {
        states: points.into_iter().map(export).collect(),
    }
}
