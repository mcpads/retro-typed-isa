//! Worklist steps for the tree in Proofs/Assignments.lean.
use super::*;

#[kani::proof]
fn budget() {
    let done: usize = kani::any();
    let pending: usize = kani::any();
    let n: usize = kani::any();
    // Both the assumptions and the expected answer use the public limit
    // from reference/analysis/registers.md, independent of the worklist.
    const LIMIT: usize = 256;
    kani::assume(done <= LIMIT && pending <= LIMIT - done);
    kani::assume(n <= LIMIT + 1);
    let remaining = LIMIT - done - pending;
    assert_eq!(can_split(done, pending, n), (1..=remaining).contains(&n));
}

#[kani::proof]
#[kani::unwind(3)]
fn binding() {
    let a: usize = kani::any();
    let b: usize = kani::any();
    kani::assume(a != b);
    let xs: [u32; 2] = kani::any();
    let ys: [u32; 2] = kani::any();
    let x = xs[usize::from(kani::any::<bool>())];
    let y = ys[usize::from(kani::any::<bool>())];
    let split = Cell::new(None);
    assert_eq!(read_binding(a, &xs, &[], &split), None);
    assert_eq!(read_binding(b, &ys, &[], &split), None);
    let (first, choices) = split.take().unwrap();
    assert_eq!(first, a);
    assert_eq!(choices.len(), 2);
    assert_eq!(choices[0], xs[0]);
    assert_eq!(choices[1], xs[1]);
    assert_eq!(read_binding(a, &xs, &[(a, x)], &split), Some(x));
    assert_eq!(read_binding(b, &ys, &[(a, x)], &split), None);
    assert_eq!(split.take().unwrap().0, b);
    let both = [(a, x), (b, y)];
    assert_eq!(read_binding(b, &ys, &both, &split), Some(y));
    assert_eq!(read_binding(a, &xs, &both, &split), Some(x));
    assert_eq!(read_binding(b, &ys, &both, &split), Some(y));
    assert!(split.get().is_none());
}
