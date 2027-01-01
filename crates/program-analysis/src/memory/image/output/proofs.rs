use super::{ImagePart, OutputError, compare};

// Two independent file cells, arbitrary contents, offsets, 64-bit addresses
// and prior claims. No assumption that the occupied byte differs in value.
#[kani::proof]
fn one_claim() {
    let file: [u8; 2] = kani::any();
    let a: u64 = kani::any();
    let value: u8 = kani::any();
    let position: Option<usize> = kani::any();
    let prior: [Option<u64>; 2] = kani::any();
    let admitted = (position == Some(0) && file[0] == value && prior[0].is_none())
        || (position == Some(1) && file[1] == value && prior[1].is_none());
    let mut requested = None;
    let part = ImagePart::Instruction(7);
    let result = compare(&file, part, a, value, position, |i| {
        requested = Some(i);
        prior[i]
    });
    assert_eq!(result.is_ok(), admitted);
    assert_eq!(requested, position.filter(|&i| i < 2));
    if let Some(i) = requested
        && let Some(first) = prior[i]
    {
        assert_eq!(
            result,
            Err(OutputError::Collision {
                first,
                second: a,
                offset: i
            })
        );
    }
}

// The file supplies base + offset, in mathematical rather than wrapping
// arithmetic. Admission requires exactly that equation. Reusing an offset
// for different addresses would invalidate the map-free comparison.
#[kani::proof]
fn linear_positions() {
    let base: u32 = kani::any();
    let address: u32 = kani::any();
    let other: u32 = kani::any();
    let i: usize = kani::any();
    let pos = super::linear_offset(base, address);
    assert_eq!(
        pos == Some(i),
        u128::from(base) + i as u128 == u128::from(address)
    );
    assert_eq!(pos.is_some(), address >= base);
    if let Some(j) = pos {
        assert_eq!(
            super::linear_offset(base, other) == Some(j),
            other == address
        );
    }
}
