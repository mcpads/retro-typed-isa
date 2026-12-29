use super::*;

// Compare the inclusion rule with direct quantification over the two
// arrivals. A later join is allowed to retain extra bytes.
#[kani::proof]
#[kani::unwind(5)]
fn proposed_bytes() {
    let a: u8 = kani::any();
    let b: u8 = kani::any();
    let c: u8 = kani::any();
    let d: u8 = kani::any();
    let proposal = [a, b, c];
    assert_eq!(valid(&proposal), a < b && b < c);
    assert!(!valid(&[]));
    kani::assume(a < b && b < c);
    let possible = [b, d];
    assert_eq!(
        covers(Some(&proposal), Some(&possible)),
        d == a || d == b || d == c
    );
    assert!(!covers(Some(&proposal), None));
    assert!(covers(None, Some(&possible)));
    assert!(covers(None, None));
}

// A single common A for every selected page. Each bit of the mask is
// specified by its positional weight, independently of the bit decoder.
#[kani::proof]
fn mask_sources() {
    let mask: u8 = kani::any();
    let k: u8 = kani::any();
    kani::assume(k < 8);
    let weight = [1u8, 2, 4, 8, 16, 32, 64, 128][usize::from(k)];
    let expected = if (mask / weight) % 2 != 0 { A } else { Mpr(k) };
    assert_eq!(source(Mpr(k), Mnemonic::Tam, mask), Some(expected));
    assert_eq!(source(Mpr(k), Mnemonic::Tma, mask), Some(Mpr(k)));
    assert_eq!(
        source(A, Mnemonic::Tma, mask) == Some(Mpr(k)),
        mask == weight
    );
    assert_eq!(source(A, Mnemonic::Tam, mask), None);
}
