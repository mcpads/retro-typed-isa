use super::at;

// All deltas, including the last byte of the largest admitted instruction.
// The independent addition uses enough width for the carry out of a VR PC.
#[kani::proof]
fn exact_address() {
    let pc: u64 = kani::any();
    let d: u8 = kani::any();
    let expected = |a: u64, width: u32| {
        let sum = u128::from(a) + u128::from(d);
        (sum < (1_u128 << width)).then_some(sum as u64)
    };
    assert_eq!(at(pc, d), expected(pc, 64));
    let a = pc as u32;
    assert_eq!(at(a, d).map(u64::from), expected(u64::from(a), 32));
    let b = pc as u16;
    assert_eq!(at(b, d).map(u64::from), expected(u64::from(b), 16));
}
