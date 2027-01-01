use super::Table;

// In a 32-bit logical address space the exclusive upper bound can be
// exactly 2^32. A valid record count can therefore describe 2^32 bytes.
#[kani::proof]
fn word_image() {
    let base = kani::any::<u32>();
    let count = kani::any::<u32>();
    let len = kani::any::<usize>();
    let size = u64::from(count) * 4;
    let end = u64::from(base) + size;
    let fits = count > 0 && end <= 1 << 32 && size == len as u64;
    let actual = Table::new(base, count, 4).and_then(|t| t.check_records(4, len));
    assert_eq!(actual.is_ok(), fits);
}

// Inspect the returned bytes and addresses independently of the layout
// arithmetic. The second row must keep its address when visited first.
#[kani::proof]
#[kani::unwind(5)]
fn two_records() {
    let bytes: [u8; 9] = kani::any();
    let base = kani::any::<u32>();
    kani::assume(base <= u32::MAX - 7);
    let n = kani::any::<usize>();
    kani::assume(n <= bytes.len());
    let table = Table::new(base, 2, 4).unwrap();
    let got = table.records::<4>(&bytes[..n]);
    assert_eq!(got.is_ok(), n == 8);
    if let Ok(mut rows) = got {
        let (last, b) = rows.next_back().unwrap();
        let (first, a) = rows.next().unwrap();
        assert_eq!((first, last), (base, base + 4));
        assert_eq!(*a, [bytes[0], bytes[1], bytes[2], bytes[3]]);
        assert_eq!(*b, [bytes[4], bytes[5], bytes[6], bytes[7]]);
        assert!(rows.next().is_none());
    }
}
