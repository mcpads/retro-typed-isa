//! Check the selected backend on a small, independently specified operation.
//! For any u64, 20*n = 16*n + 4*n fits in 69 bits. The extra, deliberately
//! wrong harness is run separately and must fail at the named assertion.

#[kani::proof]
fn product_and_flag() {
    let n: u64 = kani::any();
    let (bytes, overflow) = 20u64.overflowing_mul(n);
    let wide = u128::from(n);
    let product = (wide << 4) + (wide << 2);
    assert!(bytes == product as u64);
    assert!(overflow == (product >> 64 != 0));
}

#[kani::proof]
fn two_items() {
    let n: u64 = kani::any();
    let (bytes, overflow) = 20u64.overflowing_mul(n);
    if n == 2 {
        assert!(bytes == 40);
        assert!(!overflow);
    }
}

#[kani::proof]
fn wrong_product() {
    let n: u64 = kani::any();
    let (bytes, overflow) = 20u64.overflowing_mul(n);
    if n == 2 {
        assert!(bytes == 80);
        assert!(!overflow);
    }
}
