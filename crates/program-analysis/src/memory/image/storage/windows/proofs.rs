use super::*;

fn piece() -> Piece {
    let space = kani::any();
    let first = kani::any();
    let last = kani::any();
    let logical = kani::any();
    kani::assume(first <= last && logical <= u32::MAX - (last - first));
    Piece {
        space,
        first,
        last,
        logical,
    }
}

// Arbitrary disjoint or intersecting physical intervals and logical
// origins. Every shared byte is at or after the reported pair.
#[kani::proof]
fn overlap() {
    let a = piece();
    let b = piece();
    let witness: u32 = kani::any();
    let shared =
        |x| a.space == b.space && a.first <= x && x <= a.last && b.first <= x && x <= b.last;
    match a.overlap(b) {
        Some((x, y)) => {
            let p = a.first + (x - a.logical);
            assert_eq!(p, b.first + (y - b.logical));
            assert!(shared(p));
            assert!(!shared(witness) || witness >= p);
        }
        None => assert!(!shared(witness)),
    }
}

// A request may cross from one translation to a different one. If the
// second starts late, no prefix may be returned in place of a full cover.
#[kani::proof]
#[kani::unwind(4)]
fn split() {
    let base: u32 = kani::any();
    let offset: u32 = kani::any();
    let gap: bool = kani::any();
    kani::assume(base <= u32::MAX - 7 && offset <= u32::MAX - 3);
    let windows = Windows(vec![
        StorageWindow {
            logical: ByteSpan::new(base, 4).unwrap(),
            space: 0,
            offset,
        },
        StorageWindow {
            logical: ByteSpan::new(base + 4 + u32::from(gap), 3).unwrap(),
            space: 1,
            offset: 7,
        },
    ]);
    let bytes = ByteSpan::new(base + 2, 4).unwrap();
    let result = windows.project(bytes);
    if gap {
        assert_eq!(result.err(), Some(base + 4));
    } else {
        let mut parts = result.unwrap();
        let a = parts.next().unwrap();
        let b = parts.next().unwrap();
        assert_eq!(a.logical, base + 2);
        assert_eq!(a.start(), (0, offset + 2));
        assert_eq!(a.end(), (0, offset + 3));
        assert_eq!(b.logical, base + 4);
        assert_eq!(b.start(), (1, 7));
        assert_eq!(b.end(), (1, 8));
        assert!(parts.next().is_none());
    }
}
