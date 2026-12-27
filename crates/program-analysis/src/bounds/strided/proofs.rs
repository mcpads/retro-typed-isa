//! Use three well-formed elements per side. The public constructor has
//! independent checks for extent and alignment. Here the strides and
//! widths stay concrete through the entire search.
use super::{ByteSpan, StridedSpan};

#[kani::proof]
#[kani::unwind(2)]
fn shared_byte() {
    intersection::<4>();
}

// The opposite search has a partial period and can reach the floor sum.
#[kani::proof]
#[kani::unwind(3)]
fn mixed_strides() {
    intersection::<8>();
}

fn intersection<const STEP: u32>() {
    let a: u32 = kani::any();
    let b: u32 = kani::any();
    kani::assume(a <= u32::MAX - (3 * STEP + 1) && b <= u32::MAX - 16);
    let left = StridedSpan {
        first: 1,
        last: 3,
        stride: STEP,
        width: 2,
        extent: ByteSpan::new(a + STEP, 2 * STEP + 2).unwrap(),
    };
    let right = StridedSpan {
        first: 2,
        last: 4,
        stride: 4,
        width: 1,
        extent: ByteSpan::new(b + 8, 9).unwrap(),
    };
    let hit = |y| {
        let covers = |x| x <= y && y <= x + 1;
        (covers(a + STEP) || covers(a + 2 * STEP) || covers(a + 3 * STEP)).then_some(y)
    };
    let expected = hit(b + 8).or(hit(b + 12)).or(hit(b + 16));
    assert_eq!(left.first_shared_byte(right), expected);
}
