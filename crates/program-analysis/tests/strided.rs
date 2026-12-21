//! Exact strided memory permissions. The reference checks each individual
//! element using the ordinary contiguous-access policy.
use program_analysis::{
    ByteSpan,
    alignment::{Access, Error},
    bounds::{StridedSpan, Table},
    memory::{Policy, Reason, StridedViolation},
};
use typed_isa_core::AccessKind::{Read, Write};

fn span(addr: u32, n: u32) -> ByteSpan {
    ByteSpan::new(addr, n).unwrap()
}

#[test]
fn holes_are_neither_accessed_nor_required_to_be_writable() {
    let field = Table::new(0x1000, 2, 8)
        .unwrap()
        .field_spans(0..=1, 0, 4, 4)
        .unwrap();
    assert_eq!(field.extent(), span(0x1000, 12));
    let policy = Policy {
        writable: &[span(0x1008, 4), span(0x1000, 4)],
        protected: &[span(0x1004, 4)],
        ..Policy::default()
    };
    assert_eq!(policy.check_strided(Write, field), Ok(()));
    assert_eq!(field.first_overlap(span(0x1004, 4)), None);
    let changed = Policy {
        protected: &[span(0x100b, 1)],
        ..policy
    };
    assert_eq!(
        changed.check_strided(Write, field),
        Err(StridedViolation {
            index: 1,
            reason: Reason::Protected {
                region: 0,
                address: 0x100b
            }
        })
    );
    let split = Policy {
        readable: &[span(0x1000, 2), span(0x1002, 2), span(0x1008, 4)],
        ..policy
    };
    assert_eq!(
        split.check_strided(Read, field),
        Err(StridedViolation {
            index: 0,
            reason: Reason::Outside {
                bytes: span(0x1000, 4)
            }
        })
    );
}

#[test]
fn permission_results_match_individual_transfers_in_original_index_order() {
    for stride in 1..=6 {
        for width in 1..=6 {
            let set = StridedSpan::new(3, 2..=7, stride, width, 1).unwrap();
            let elem = |i| span(3 + i * stride, width);
            assert_eq!(set.element(1), None);
            assert_eq!(set.element(8), None);
            for at in 0..58 {
                let hole = span(at, 3);
                let first = (2..=7).find(|&i| elem(i).overlaps(hole));
                assert_eq!(set.first_overlap(hole), first);
                for length in [1, 5, 9, 18, 50] {
                    let policy = Policy {
                        readable: &[span(0, 30), span(28, length)],
                        writable: &[span(27, length), span(0, 12), span(9, length), span(12, 15)],
                        protected: &[span(40, 5), hole, span(42, 1)],
                    };
                    for kind in [Read, Write] {
                        let expected = (2..=7).find_map(|i| {
                            assert_eq!(set.element(i), Some(elem(i)));
                            policy
                                .check(Access {
                                    kind,
                                    bytes: elem(i),
                                })
                                .err()
                                .map(|reason| StridedViolation { index: i, reason })
                        });
                        assert_eq!(
                            policy.check_strided(kind, set).err(),
                            expected,
                            "{kind:?} {at} {length} {set:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn all_32_bit_indices_and_an_overflowing_next_stride_need_no_enumeration() {
    let last = u32::MAX;
    let all = StridedSpan::new(0, 0..=last, 1, 1, 1).unwrap();
    let full = Policy {
        writable: &[span(last, 1), span(0, last)],
        ..Policy::default()
    };
    full.check_strided(Write, all).unwrap();
    assert_eq!(all.first_overlap(span(last, 1)), Some(last));
    let short = Policy {
        writable: &[span(0, last)],
        ..full
    };
    assert_eq!(
        short.check_strided(Write, all),
        Err(StridedViolation {
            index: last,
            reason: Reason::Outside {
                bytes: span(last, 1)
            }
        })
    );
    let sparse = StridedSpan::new(0, 0..=1, last, 1, 1).unwrap();
    assert_eq!(sparse.first_overlap(span(1, last - 1)), None);
    full.check_strided(Write, sparse).unwrap();
    assert_eq!(StridedSpan::new(0, 0..=1, last, 2, 1), Err(Error::Overflow));
    assert_eq!(
        StridedSpan::new(0, 0..=1, 3, 2, 2),
        Err(Error::Misaligned {
            address: 3,
            alignment: 2
        })
    );
    assert_eq!(
        StridedSpan::new(0, 0..=1, 0, 1, 1),
        Err(Error::InvalidLayout)
    );
}

#[test]
fn two_strided_layouts_intersect_only_where_both_select_a_byte() {
    let mut layouts = Vec::new();
    for offset in 0..5 {
        for stride in 1..=6 {
            for width in 1..=7 {
                let field = StridedSpan::new(offset, 1..=5, stride, width, 1).unwrap();
                let mut mask = 0u64;
                for i in 1..=5 {
                    for delta in 0..width {
                        mask |= 1 << (offset + i * stride + delta);
                    }
                }
                layouts.push((field, mask));
            }
        }
    }
    for &(x, left) in &layouts {
        for &(y, right) in &layouts {
            let common = left & right;
            let expected = (common != 0).then(|| common.trailing_zeros());
            assert_eq!(x.first_shared_byte(y), expected, "{x:?} and {y:?}");
        }
    }
}

#[test]
fn interleaved_and_late_intersections_do_not_require_walking_the_progressions() {
    let evens = StridedSpan::new(0, 0..=u32::MAX / 2, 2, 1, 1).unwrap();
    let odds = StridedSpan::new(1, 0..=u32::MAX / 2, 2, 1, 1).unwrap();
    assert_eq!(evens.first_shared_byte(odds), None);
    let a = StridedSpan::new(0, 0..=65535, 65537, 1, 1).unwrap();
    let b = StridedSpan::new(65535, 0..=65535, 65536, 1, 1).unwrap();
    assert_eq!(a.first_shared_byte(b), Some(u32::MAX));
    let all = StridedSpan::new(0, 0..=u32::MAX, 1, 1, 1).unwrap();
    assert_eq!(all.first_shared_byte(b), Some(65535));
}
