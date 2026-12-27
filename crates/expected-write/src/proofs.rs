//! Mathematical endpoints and point membership. No BTreeMap or image-sized
//! allocation is needed to range over every machine-sized offset.
use super::{WritePlanError, checked_write_range, gaps_between, original_bytes};

#[kani::proof]
fn nonempty_representable_extent() {
    let start: usize = kani::any();
    let len: usize = kani::any();
    let end = start as u128 + len as u128;
    let extent = checked_write_range("", start, len);
    match extent {
        Err(WritePlanError::EmptyWrite { .. }) => assert_eq!(len, 0),
        Err(WritePlanError::WriteRangeOverflow { .. }) => assert!(end > usize::MAX as u128),
        Ok(r) => {
            assert!(len > 0);
            assert_eq!(r.start, start);
            assert_eq!(r.end as u128, end);
        }
        _ => panic!("unexpected extent decision"),
    }
}

#[kani::proof]
fn straddling_input() {
    let bytes: [u8; 5] = kani::any();
    let n: usize = kani::any();
    kani::assume(n <= bytes.len());
    let start: usize = kani::any();
    let end: usize = kani::any();
    kani::assume(start < end);
    let overlap = original_bytes(&bytes[..n], &(start..end));
    if start >= n {
        assert!(overlap.is_empty());
    } else {
        assert_eq!(overlap.len(), (n - start).min(end - start));
        let i: usize = kani::any();
        if i < overlap.len() {
            assert_eq!(overlap[i], bytes[start + i]);
        }
    }
}

#[kani::proof]
#[kani::unwind(5)]
fn ownership_complement() {
    let lo: usize = kani::any();
    let hi: usize = kani::any();
    let [(a, b), (c, d)]: [(usize, usize); 2] = kani::any();
    kani::assume(a < b && b <= c && c < d);
    let used = [(a, b), (c, d)]
        .into_iter()
        .filter(|(start, _)| *start < hi);
    let i: usize = kani::any();
    let mut seen = false;
    let mut cursor = lo;
    for gap in gaps_between(lo..hi, used) {
        assert!(gap.start >= cursor && gap.start < gap.end && gap.end <= hi);
        cursor = gap.end;
        if gap.contains(&i) {
            assert!(!seen);
            seen = true;
        }
    }
    let free = !(a <= i && i < b || c <= i && i < d);
    assert_eq!(seen, lo <= i && i < hi && free);
}
