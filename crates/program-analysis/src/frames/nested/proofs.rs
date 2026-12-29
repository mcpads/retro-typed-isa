//! Widen the quantities to mathematical sums. Power-of-two congruence is
//! checked from the low bits, independently of the production divisions.
use super::{CallStep, charge};

#[kani::proof]
fn charge_and_alignment() {
    let site = CallStep {
        caller: 0,
        input: 0,
        depth: kani::any(),
        record: kani::any(),
        callee: 1,
    };
    let (a, b): (u8, u8) = kani::any();
    kani::assume(a < 32 && b < 32);
    let limit: u32 = kani::any();
    let child: u32 = kani::any();
    let base = u64::from(site.depth) + u64::from(site.record);
    let peak = base + u64::from(child);
    let fits = peak <= u64::from(limit);
    let aligned = a >= b && base & ((1u64 << b) - 1) == 0;
    let actual = charge(site, 1 << a, 1 << b, child, limit);
    assert_eq!(
        actual.ok().map(u64::from),
        (fits && aligned).then_some(peak)
    );
}
