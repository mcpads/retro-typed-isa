//! CPU900H §3.2.5 and pp. 46, 91. Enumerate byte sets within each
//! named storage cell. Two views can start together yet have unequal extent.
use tlcs900h::{AnalysisPoint, Location, Tlcs900H};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
    StaticSemantics,
    StorageRelation::{Disjoint, Overlapping, Same},
};

fn view(primary: u8, code: u8) -> Location {
    let locate = |op, kind| {
        let (_, facts) =
            Tlcs900H::decode_with_semantics(&[primary, op, code], &AnalysisPoint::new(0)).unwrap();
        let sides: Vec<_> = facts
            .location_accesses
            .iter()
            .filter(|a| a.kind == kind)
            .collect();
        assert_eq!(sides.len(), 1);
        assert_eq!(sides[0].occurrence, Always);
        sides[0].location
    };
    let dst = locate(0x2e, Write);
    let src = locate(0x2f, Read);
    assert_eq!(Tlcs900H::storage_relation(&dst, &src), Same);
    dst
}

#[test]
fn all_control_views_intersect_exactly_on_shared_bytes() {
    let mut views = Vec::new();
    let mut cell = |start: u8, len: u8| {
        for (primary, width) in [(0xc9, 1), (0xd9, 2), (0xe9, 4)] {
            for part in 0..len / width {
                let code = start + part * width;
                let bytes = ((1u64 << width) - 1) << code;
                views.push((bytes, view(primary, code)));
            }
        }
    };
    for channel in 0..4 {
        cell(4 * channel, 4); // DMAS
        cell(0x10 + 4 * channel, 4); // DMAD
        cell(0x20 + 4 * channel, 2); // DMAC
        cell(0x22 + 4 * channel, 1); // DMAM
    }
    cell(0x3c, 2); // INTNEST
    assert_eq!(views.len(), 46 + 21 + 8);
    let mut mismatches = 0;
    let mut first = None;
    for &(mask_a, a) in &views {
        for &(mask_b, b) in &views {
            let expected = if mask_a == mask_b {
                Same
            } else if mask_a & mask_b == 0 {
                Disjoint
            } else {
                Overlapping
            };
            let actual = Tlcs900H::storage_relation(&a, &b);
            if expected != actual {
                mismatches += 1;
                first.get_or_insert((mask_a, mask_b, a, b, expected, actual));
            }
        }
    }
    assert_eq!(mismatches, 0, "first {first:x?}");
}
