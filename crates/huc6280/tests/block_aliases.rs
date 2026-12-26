// Hudson HuC6280 Software Manual instruction summary and S8-90..98.
// Compare addresses reached. TII is INC <- INC in the summary.
use huc6280::{AnalysisPoint, HuC6280, Location, MemoryAddress, TState};
use typed_isa_core::{
    AccessKind::{Read, Write},
    StaticSemantics,
    StorageRelation::{self, *},
};
fn operand(bytes: &[u8]) -> Location {
    let (_, f) =
        HuC6280::decode_with_semantics(bytes, &AnalysisPoint::new(0x4000, TState::Clear)).unwrap();
    let kind = if matches!(bytes[0], 0x73 | 0xc3 | 0xd3 | 0xe3) {
        Write
    } else {
        Read
    };
    f.location_accesses
        .into_iter()
        .find(|a| {
            a.kind == kind
                && matches!(a.location,Location::Memory(m) if m.address!=MemoryAddress::Stack)
        })
        .unwrap()
        .location
}
fn check(a: &[u8], b: &[u8], r: StorageRelation) {
    let (l, t) = (operand(a), operand(b));
    assert_eq!(HuC6280::storage_relation(&l, &t), r);
    assert_eq!(HuC6280::storage_relation(&t, &l), r);
}
#[test]
fn full_length_repeats_and_reversed_blocks_compare_by_cell() {
    check(
        &[0x73, 0, 0, 0x45, 0x23, 0, 0],
        &[0xc3, 0, 0, 1, 0, 0, 0],
        Same,
    );
    check(&[0xd3, 0, 0, 0x45, 0x23, 0, 0], &[0xad, 0x45, 0x23], Same);
    check(
        &[0x73, 0, 0, 0xfc, 0xff, 9, 0],
        &[0xc3, 0, 0, 4, 0, 9, 0],
        Same,
    );
    check(&[0x73, 0, 0, 0xfc, 0xff, 9, 0], &[0xad, 5, 0], Disjoint);
    check(&[0x73, 0, 0, 1, 0, 0xff, 0xff], &[0xad, 0, 0], Disjoint);
}
#[test]
fn alternating_addresses_wrap_at_ffff_and_stop_after_a_single_byte() {
    let both = [0xe3, 0, 0, 0xff, 0xff, 0, 0];
    check(&both, &[0xf3, 0xff, 0xff, 0, 0, 3, 0], Same);
    check(&both, &[0x6c, 0xff, 0xff], Same);
    check(&both, &[0xad, 0, 0], Overlapping);
    check(&[0xe3, 0, 0, 0xff, 0xff, 1, 0], &[0xad, 0, 0], Disjoint);
}
#[test]
fn zero_page_pointer_wrap_is_separate_from_linear_progression() {
    let ptr = [0xb2, 0xff];
    check(&ptr, &[0x73, 0, 0, 0xff, 0x20, 2, 0], Overlapping);
    check(&ptr, &[0xd3, 0, 0, 0, 0x20, 0, 0], Overlapping);
    check(&ptr, &[0xad, 0, 0x21], Disjoint);
    check(&ptr, &[0xb5, 0], Unknown);
}
