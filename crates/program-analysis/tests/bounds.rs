use program_analysis::{
    ByteSpan, alignment,
    bounds::{Error, Table, check_disjoint},
};

#[test]
fn records_keep_original_bytes_and_addresses_at_both_ends() {
    // Repeated contents have distinct addresses. Reading from the back
    // must not restart numbering relative to the unconsumed suffix.
    let table = Table::new(0xffff_fff7, 3, 3).unwrap();
    let data = [1, 2, 3, 5, 4, 3, 1, 2, 3];
    let mut rows = table.records::<3>(&data).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows.next_back(), Some((0xffff_fffd, &[1, 2, 3])));
    assert_eq!(rows.next(), Some((0xffff_fff7, &[1, 2, 3])));
    let (base, row) = rows.next_back().unwrap();
    assert_eq!((base, row), (0xffff_fffa, &[5, 4, 3]));
    assert!(std::ptr::eq(row.as_ptr(), data[3..].as_ptr()));
    assert_eq!(rows.next(), None);
}

#[test]
fn records_reject_the_entire_input_before_returning_any_row() {
    let table = Table::new(0x7ffc, 2, 4).unwrap();
    for n in [0, 4, 7, 9, 12] {
        assert!(table.records::<4>(&[0; 12][..n]).is_err());
    }
    // Eight bytes fit either way. The declared record width decides.
    assert!(table.records::<0>(&[0; 8]).is_err());
    assert!(table.records::<2>(&[0; 8]).is_err());
    assert!(table.records::<8>(&[0; 8]).is_err());
    let bytes = [0x12, 0x34, 0x56, 0x78, 0xfe, 0xdc, 0xba, 0x98];
    let rows = table.records::<4>(&bytes).unwrap();
    assert_eq!(
        rows.map(|(at, b)| (at, u32::from_be_bytes(*b)))
            .collect::<Vec<_>>(),
        [(0x7ffc, 0x1234_5678), (0x8000, 0xfedc_ba98)]
    );
}

#[test]
fn references_identify_a_whole_object_even_when_others_fit() {
    let first = Table::new(0x1000, 2, 16).unwrap();
    let second = Table::new(0x1020, 2, 16).unwrap();
    check_disjoint(&[second.bytes(), first.bytes()]).unwrap();
    first.check_target(0x1000, 2).unwrap();
    for actual in [0x1004, 0x1020] {
        assert_eq!(
            first.check_target(actual, 2),
            Err(Error::Pointer {
                expected: 0x1000,
                actual
            })
        );
    }
    for actual in [0, 1, 3, u32::MAX] {
        assert_eq!(
            first.check_target(0x1000, actual),
            Err(Error::Count {
                expected: 2,
                actual
            })
        );
    }
}

#[test]
fn a_read_must_belong_to_the_selected_record() {
    let table = Table::new(0x2000, 3, 6).unwrap();
    let word = alignment::check(0x2004, 4, 4).unwrap();
    assert!(table.bytes().contains(word));
    for index in [0, 1] {
        assert!(matches!(
            table.check_access(index, word),
            Err(Error::Access { .. })
        ));
    }
    let half = alignment::check(0x2006, 2, 2).unwrap();
    table.check_access(1, half).unwrap();
    assert!(table.check_access(0, half).is_err());
    assert_eq!(
        table.check_access(3, half),
        Err(Error::Index { index: 3, count: 3 })
    );
    assert_eq!(table.field(1..=1, 0, 2, 2).unwrap(), half);
    assert!(matches!(
        table.field(0..=0, 4, 4, 4),
        Err(Error::Field { .. })
    ));
}

// Enumerate concrete byte addresses independently of ByteSpan arithmetic.
fn enumerate(
    base: u32,
    size: u32,
    indices: std::ops::RangeInclusive<u32>,
    offset: u32,
    width: u32,
    align: u32,
) -> Option<(u64, u64)> {
    let mut bytes = Vec::new();
    for index in indices {
        let start = u64::from(base) + u64::from(index * size + offset);
        if index >= 4 || !start.is_multiple_of(u64::from(align)) {
            return None;
        }
        for byte in 0..width {
            if offset + byte >= size {
                return None;
            }
            bytes.push(start + u64::from(byte));
        }
    }
    Some((*bytes.first()?, *bytes.last()?))
}

#[test]
fn field_bounds_match_individual_byte_addresses() {
    let ranges = (0..=4).flat_map(|lo| (0..=4).map(move |hi| lo..=hi));
    let fields = [0, 1, 2, 4]
        .into_iter()
        .flat_map(|w| [1, 2, 4].map(|a| (w, a)));
    for base in [0u32, 1, 0x8000_0002, u32::MAX - 19] {
        for size in 1..=5 {
            let table = Table::new(base, 4, size).unwrap();
            for indices in ranges.clone() {
                for offset in 0..=size {
                    for (width, align) in fields.clone() {
                        let expected = enumerate(base, size, indices.clone(), offset, width, align);
                        let result = table.field(indices.clone(), offset, width, align);
                        let actual = result
                            .ok()
                            .map(|b| (u64::from(b.first()), u64::from(b.last())));
                        assert_eq!(
                            actual, expected,
                            "{table:?} {indices:?} {offset}+{width} align {align}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn the_last_byte_can_be_the_end_of_the_address_space() {
    for (base, count, size) in [(0, 0, 1), (0, 1, 0), (1, 2, 1 << 31), (0, u32::MAX, 2)] {
        assert!(Table::new(base, count, size).is_err());
    }
    let full = Table::new(0, 2, 1 << 31).unwrap();
    assert_eq!(full.bytes().last(), u32::MAX);
    assert_eq!(full.field(0..=1, 0, 1 << 31, 1).unwrap(), full.bytes());
    let last = Table::new(u32::MAX, 1, 1).unwrap();
    last.check_access(0, ByteSpan::new(u32::MAX, 1).unwrap())
        .unwrap();
    assert!(last.field(0..=0, 0, 1, 3).is_err());
    assert!(last.field(0..=0, u32::MAX, 2, 1).is_err());
    assert!(last.field(0..=0, 1, u32::MAX, 1).is_err());
    assert!(full.field(0..=u32::MAX, 0, 1, 1).is_err());
}

#[test]
fn overlaps_report_original_positions_and_the_first_shared_byte() {
    let span = |base, n| ByteSpan::new(base, n).unwrap();
    check_disjoint(&[]).unwrap();
    check_disjoint(&[span(6, 2), span(0, 4), span(4, 2)]).unwrap();
    for inside in [span(3, 3), span(3, 1), span(3, 9)] {
        assert_eq!(
            check_disjoint(&[inside, span(0, 2), span(2, 2)]),
            Err(Error::Overlap {
                left: 2,
                right: 0,
                address: 3
            })
        );
    }
    let last = span(u32::MAX, 1);
    assert!(check_disjoint(&[last, last]).is_err());
}
