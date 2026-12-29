//! Treat the bus as 256 banks of 8,192 bytes. Compare the address
//! lines with the independent quotient/remainder characterization.
use super::{PageError, PageMap};

#[kani::proof]
#[kani::unwind(9)]
fn byte_identity() {
    let mpr: [Option<u8>; 8] = kani::any();
    let map = PageMap::new(mpr);
    let a: u16 = kani::any();
    let b: u16 = kani::any();
    let bank = |n: u16| mpr[usize::from(n) / 8192];
    match bank(a) {
        None => assert_eq!(map.bus(a), Err(PageError::Unmapped(a))),
        Some(page) => {
            let address = map.bus(a).unwrap();
            assert_eq!(address / 8192, u32::from(page));
            assert_eq!(address % 8192, u32::from(a) % 8192);
            assert_eq!(
                map.bus(b) == Ok(address),
                bank(b) == Some(page) && a % 8192 == b % 8192
            );
        }
    }
}

// Any byte belongs to the first piece exactly when it is in the
// request and in the first logical page. Also check its bus offset.
#[kani::proof]
#[kani::unwind(9)]
fn first_page_coverage() {
    let mpr: [Option<u8>; 8] = kani::any();
    let first: u16 = kani::any();
    let last: u16 = kani::any();
    kani::assume(first <= last);
    let witness: u16 = kani::any();
    let space = kani::any();
    let result = PageMap::new(mpr).piece(first, last, space);
    let page = usize::from(first) / 8192;
    let Some(bank) = mpr[page] else {
        assert_eq!(result, Err(PageError::Unmapped(first)));
        return;
    };
    let view = result.unwrap();
    assert_eq!(view.space, space);
    let i = u32::from(witness);
    let inside = first <= witness && witness <= last && usize::from(witness) / 8192 == page;
    assert_eq!(
        view.logical.first() <= i && i <= view.logical.last(),
        inside
    );
    if inside {
        assert_eq!(
            view.offset + (i - view.logical.first()),
            u32::from(bank) * 8192 + i % 8192
        );
    }
}
