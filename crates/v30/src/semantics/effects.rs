//! NEC 16-bit V Series PREPARE, pp. 120–121. Any byte k below the
//! original pointer belongs to exactly one segment iff it is in a
//! transferred word. No dependence on the implementation's chunk size.
use super::*;

#[kani::proof]
#[kani::unwind(4)]
fn prepare_storage() {
    let level = u16::from(kani::any::<u8>());
    let save: bool = kani::any();
    let words = if save {
        level + 1
    } else {
        level.saturating_sub(1)
    };
    let k = i32::from(kani::any::<i16>());
    let mut count = 0;
    let mut total = 0;
    descending_words(words, |disp, len| {
        assert!(disp < 0 && disp % 2 == 0 && len != 0 && len % 2 == 0);
        let first = i32::from(disp);
        let end = first + i32::from(len);
        assert!(end <= 0);
        total += i32::from(len);
        count += i32::from(first <= k && k < end);
    });
    let bytes = i32::from(words) * 2;
    assert_eq!(total, bytes);
    assert_eq!(count, i32::from(-bytes <= k && k < 0));
}
