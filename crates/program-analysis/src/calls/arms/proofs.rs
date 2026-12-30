use super::accepts;

// For two arbitrary facts, a required register must have exactly one
// distinct value. An empty association is insufficient even if the
// contract accepts every numeric value.
#[kani::proof]
#[kani::unwind(4)]
fn known_argument() {
    let (a, x): (u8, u32) = kani::any();
    let (b, y): (u8, u32) = kani::any();
    let register: u8 = kani::any();
    let lower: u32 = kani::any();
    let upper: u32 = kani::any();
    let within = |v| lower <= v && v <= upper;
    let expected = match (a == register, b == register) {
        (false, false) => false,
        (true, false) => within(x),
        (false, true) => within(y),
        (true, true) => x == y && within(x),
    };
    let facts = [(a, x), (b, y)];
    assert_eq!(accepts(&facts, &register, &(lower..=upper)), expected);
}
