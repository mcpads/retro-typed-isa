// MOS MCS6500 Programming Manual, zero-page and absolute indexed
// addressing and stack. NESdev, Programming with unofficial opcodes.
use rp2a03::{Location as L, MemoryAddress as M, Rp2A03 as Cpu};
use typed_isa_core::{StaticSemantics, StorageRelation as S};

fn memory(bytes: &[u8], pointer: bool) -> L {
    let (_, f) = Cpu::decode_with_semantics(bytes, &0x8000).unwrap();
    f.location_accesses
        .into_iter()
        .map(|a| a.location)
        .find(|l| matches!(l,L::Memory(m) if matches!(m,M::Pointer{..})==pointer))
        .unwrap()
}
fn check(a: L, b: L, expected: S) {
    assert_eq!(Cpu::storage_relation(&a, &b), expected, "{a:?} vs {b:?}");
    assert_eq!(Cpu::storage_relation(&b, &a), expected, "{b:?} vs {a:?}");
}

#[test]
fn zero_page_and_stack_do_not_escape_their_pages() {
    let s = memory(&[0x48], false);
    let z = memory(&[0xb5, 0xf0], false);
    let p = memory(&[0xa1, 0xff], true);
    let fixed = |n| L::Memory(M::Direct(n));
    check(z, s, S::Disjoint);
    check(p, s, S::Disjoint);
    check(z, fixed(0x100), S::Disjoint);
    check(s, fixed(0x100), S::Unknown);
    check(s, fixed(0x1ff), S::Unknown);
    check(s, fixed(0x200), S::Disjoint);
    check(p, fixed(0), S::Unknown);
    check(s, L::Memory(M::InterruptVector), S::Disjoint);
    let y = memory(&[0xb9, 0x80, 0xff], false);
    check(y, fixed(0x007f), S::Unknown);
    check(y, fixed(0x0080), S::Disjoint);
    check(y, s, S::Disjoint);
}

#[test]
fn indexing_before_fetching_both_pointer_bytes_keeps_the_relative_offsets() {
    let pair = memory(&[0xa1, 0xff], true);
    check(pair, memory(&[0xb5, 0], false), S::Overlapping);
    check(pair, memory(&[0xa1, 0], true), S::Overlapping);
    check(pair, memory(&[0xb5, 1], false), S::Disjoint);
    check(pair, memory(&[0xb6, 1], false), S::Unknown); // Y is independent.
    check(pair, memory(&[0xbd, 0, 0], false), S::Overlapping);
    check(
        memory(&[0xbd, 0, 0], false),
        memory(&[0xb5, 0], false),
        S::Same,
    );
    check(
        memory(&[0xbd, 1, 0], false),
        memory(&[0xb5, 1], false),
        S::Unknown,
    );
    check(
        memory(&[0xbd, 1, 0], false),
        memory(&[0xbd, 2, 0], false),
        S::Disjoint,
    );
}

#[test]
fn unstable_stores_cannot_certify_the_address_of_a_normal_store() {
    for (op, sta) in [
        (0x93, 0x91),
        (0x9b, 0x99),
        (0x9c, 0x9d),
        (0x9e, 0x99),
        (0x9f, 0x99),
    ] {
        check(
            memory(&[op, 0xff, 0x12], false),
            memory(&[sta, 0xff, 0x12], false),
            S::Unknown,
        );
    }
    // The pointer fetch itself is unaffected.
    check(
        memory(&[0x93, 0xff], true),
        memory(&[0x91, 0xff], true),
        S::Same,
    );
}
