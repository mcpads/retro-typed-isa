//! reference/analysis, path joins and the existential exit obligation.
use super::*;

#[kani::proof]
#[kani::unwind(3)]
fn latest_queued_entry() {
    let [seed, a, b]: [u8; 3] = kani::any();
    let refined = kani::any();
    let count: usize = kani::any();
    let mut work = Work::new(1, seed);
    assert_eq!(work.pop(), Some((0, seed)));
    // Entry is also a join point with just one graph predecessor.
    work.offer(0, a, refined, count, &|x, y| Some(x | y))
        .unwrap();
    work.offer(0, b, refined, count, &|x, y| Some(x | y))
        .unwrap();
    let union = seed | a | b;
    assert_eq!(work.pop(), (seed != union).then_some((0, union)));
    assert!(work.pop().is_none());
}

#[kani::proof]
#[kani::unwind(3)]
fn changed_nonentry() {
    let [a, b]: [u8; 2] = kani::any();
    let refined = kani::any();
    let count: usize = kani::any();
    let mut work = Work::new(2, 0u8);
    assert_eq!(work.pop(), Some((0, 0)));
    // An already visited non-entry with a new incoming value. In a
    // single refined stream the transfer is assumed monotone.
    let refuse: bool = kani::any();
    work.offer(1, a, refined, count, &|_, _| None).unwrap();
    assert_eq!(work.pop(), Some((1, a)));
    let next = a | b;
    let result = work.offer(1, next, refined, count, &|x, y| (!refuse).then_some(x | y));
    let changed = next != a;
    let conflict = changed && refuse && (!refined || count != 1);
    assert_eq!(result.is_err(), conflict);
    assert_eq!(work.pop(), (changed && !conflict).then_some((1, next)));
    assert!(work.pop().is_none());
}

#[kani::proof]
#[kani::unwind(3)]
fn conflict_or_existing_upper_bound() {
    let [old, incoming]: [u8; 2] = kani::any();
    let exact: bool = kani::any();
    let mut work = Work::new(1, old);
    assert_eq!(work.pop(), Some((0, old)));
    let answer = work.offer(0, incoming, true, 1, &|a, b| (!exact).then_some(a | b));
    assert_eq!(answer.is_err(), exact && incoming != old);
    let changed = !exact && incoming & !old != 0;
    assert_eq!(work.pop(), changed.then_some((0, old | incoming)));
    assert!(work.pop().is_none());
}

#[kani::proof]
#[kani::unwind(3)]
fn reverse_reachability() {
    // All directed two-node graphs, including self-edges and zero,
    // one or two allowed exits. Any shortest path uses ≤1 edge.
    let [[aa, ab], [ba, bb]]: [[bool; 2]; 2] = kani::any();
    let [a, b]: [bool; 2] = kani::any();
    let mut graph = [Vec::with_capacity(2), Vec::with_capacity(2)];
    if aa {
        graph[0].push(0);
    }
    if ab {
        graph[1].push(0);
    }
    if ba {
        graph[0].push(1);
    }
    if bb {
        graph[1].push(1);
    }
    let mut ends = Vec::with_capacity(2);
    if a {
        ends.push(0);
    }
    if b {
        ends.push(1);
    }
    let mut result = [a, b];
    mark_returns(&graph, &mut result, ends);
    assert_eq!(result, [a || ab && b, b || ba && a]);
}
