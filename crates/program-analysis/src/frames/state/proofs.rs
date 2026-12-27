//! Save slots must lie entirely in the current private allocation.
//! Check all u32 depths and offsets against widened byte coordinates.
use super::*;

#[kani::proof]
fn slot() {
    let depth: u32 = kani::any();
    let offset: u32 = kani::any();
    let size: u32 = kani::any();
    let mut frame = State::<u8>::new(&[]);
    frame.reserve(depth).unwrap();
    let key = frame.key(offset, size);
    if size != 0 && u64::from(offset) + u64::from(size) <= u64::from(depth) {
        assert_eq!(key, Ok(depth - offset));
    } else {
        assert_eq!(key, Err(Violation::Stack));
    }
    let reserve = frame.reserve(size);
    assert_eq!(
        reserve.is_ok(),
        u64::from(depth) + u64::from(size) < 1u64 << 32
    );
    assert_eq!(
        frame.depth,
        if reserve.is_ok() { depth + size } else { depth }
    );
}

// The release and overwrite predicates run on every private save.
// An arbitrary retained byte must be live and outside the write. A
// rejected save has a concrete witness, even for one byte of overlap.
#[kani::proof]
fn retention() {
    let key: u32 = kani::any();
    let bytes: u32 = kani::any();
    let low: u32 = kani::any();
    let high: u32 = kani::any();
    let depth: u32 = kani::any();
    kani::assume(bytes > 0 && bytes <= key && low < high);
    let saved = Save {
        bytes,
        source: Value::Entry(0u8),
    };
    let holds = |b| b <= key && key - b < bytes;
    let written = |b| low < b && b <= high;
    let witness: u32 = kani::any();
    if saved.inside(key, depth) {
        assert!(!holds(witness) || witness <= depth);
    } else {
        assert!(holds(key) && depth < key);
    }
    if saved.disjoint(key, low, high) {
        assert!(!holds(witness) || !written(witness));
    } else {
        let b = key.min(high);
        assert!(holds(b) && written(b));
    }
}
