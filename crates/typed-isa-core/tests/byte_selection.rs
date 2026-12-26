//! Address-order sets computed without assuming any CPU endianness.
use typed_isa_core::{ByteSelection::*, RelativeBytes as Bytes, StorageRelation::*};
#[test]
fn compare_sets_only_when_every_possible_base_agrees() {
    let a = Bytes {
        displacement: -1,
        width: 4,
        selection: Through { element_bytes: 1 },
    };
    let b = Bytes {
        selection: From { element_bytes: 1 },
        ..a
    };
    assert_eq!(a.offsets(0), Some(-4..0));
    assert_eq!(b.offsets(0), Some(-1..0));
    assert_eq!(a.relation(b, None), Overlapping);
    let full = Bytes {
        selection: Aligned,
        ..a
    };
    assert_eq!(a.relation(full, Some(0)), Same);
    assert_eq!(a.relation(full, None), Unknown);
    assert_eq!(
        a.relation(
            Bytes {
                displacement: 4,
                ..b
            },
            None
        ),
        Disjoint
    );
}
#[test]
fn element_boundaries_and_invalid_block_sizes() {
    let q = Bytes {
        displacement: 0,
        width: 16,
        selection: From { element_bytes: 4 },
    };
    assert_eq!(q.offsets(7), Some(-3..9));
    for invalid in [
        Bytes { width: 3, ..q },
        Bytes { width: 0, ..q },
        Bytes {
            selection: Through { element_bytes: 3 },
            ..q
        },
        Bytes {
            selection: From { element_bytes: 0 },
            ..q
        },
    ] {
        assert_eq!(invalid.offsets(0), None);
        assert_eq!(invalid.relation(q, None), Unknown);
    }
}
