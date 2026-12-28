//! Image placement for paired writes. Use widened coordinates for
//! endpoints and independent observations of the predecessor bytes.
use super::*;

#[kani::proof]
#[kani::unwind(6)]
fn mapped_bytes() {
    let start: usize = kani::any();
    let n: usize = kani::any();
    kani::assume(n <= 4);
    let file: [Option<usize>; 4] = kani::any();
    let end = start as u128 + n as u128;
    let actual = file_range(start, n, |i| file[i]);
    let covered =
        |i: usize| i >= n || file[i].map(|x| x as u128) == Some(start as u128 + i as u128);
    let valid = end <= usize::MAX as u128 && covered(0) && covered(1) && covered(2) && covered(3);
    assert_eq!(actual.is_ok(), valid);
    if let Ok(range) = actual {
        assert_eq!(range.start, start);
        assert_eq!(range.end as u128, end);
    }
}

#[kani::proof]
fn windows() {
    let [a, b, c, d]: [usize; 4] = kani::any();
    kani::assume(a < b && c < d);
    let shared = overlap(&(a..b), &(c..d));
    let byte: usize = kani::any();
    if shared {
        let witness = a.max(c);
        assert!(a <= witness && witness < b && c <= witness && witness < d);
    } else {
        assert!(!(a <= byte && byte < b && c <= byte && byte < d));
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn predecessor() {
    let image: [u8; 4] = kani::any();
    let before: [u8; 2] = kani::any();
    let [a, b]: [usize; 2] = kani::any();
    let valid = matches_predecessor(&image, &(a..b), &before);
    assert_eq!(
        valid,
        a <= 2 && b == a + 2 && image[a] == before[0] && image[a + 1] == before[1]
    );
}
