//! NEC U10504EJ7V0UM00 ch. 16, native big-endian diagrams for LWL/LWR,
//! LDL/LDR and store counterparts. SC/SCD store only when LLBit permits.
use typed_isa_core::{
    AccessKind, AccessOccurrence as O, ReferenceKind as K, StaticSemantics, StorageRelation as S,
};
use vr4300::{AnalysisPoint, GeneralRegister, Location as L, Reference::Memory, Vr4300Fr0 as Cpu};

fn facts(word: u32) -> vr4300::InstructionSemantics {
    Cpu::decode_with_semantics(&word.to_be_bytes(), &AnalysisPoint::new(0))
        .unwrap()
        .1
}
fn loc(word: u32) -> L {
    facts(word)
        .location_accesses
        .into_iter()
        .find(|x| matches!(x.location, L::Memory(_)))
        .unwrap()
        .location
}

#[test]
fn big_endian_merges_select_the_bytes_that_are_actually_transferred() {
    for (word, address, byte_len, kind) in [
        (0x8801_0001, 1, 3, K::Read),
        (0x9801_0001, 0, 2, K::Read),
        (0xa801_ffff, u64::MAX, 1, K::Write),
        (0xb801_ffff, u64::MAX - 3, 4, K::Write),
        (0x6801_0003, 3, 5, K::Read),
        (0x6c01_0003, 0, 4, K::Read),
        (0xb001_0007, 7, 1, K::Write),
        (0xb401_0007, 0, 8, K::Write),
    ] {
        let f = facts(word);
        let [r] = &f.static_references[..] else {
            panic!()
        };
        assert_eq!(
            (r.target, r.kind, r.occurrence),
            (Memory { address, byte_len }, kind, O::Always),
            "{word:08x}"
        );
    }
    assert_eq!(
        Cpu::storage_relation(&loc(0x8801_0001), &loc(0x9801_0001)),
        S::Overlapping
    );
    assert_eq!(
        Cpu::storage_relation(&loc(0x8801_0000), &loc(0x9801_0003)),
        S::Same
    );
    assert_eq!(
        Cpu::storage_relation(&loc(0x8881_0001), &loc(0x9881_0001)),
        S::Overlapping
    );
}

#[test]
fn the_incoming_register_is_needed_only_by_partial_loads() {
    for (word, read) in [
        (0x8801_0000, None),
        (0x9801_0003, None),
        (0x9801_0000, Some(O::Always)),
        (0x9881_0000, Some(O::Conditional)),
    ] {
        let f = facts(word);
        assert_eq!(
            f.location_accesses
                .iter()
                .find(|a| a.location == L::GeneralRegister(GeneralRegister::AT)
                    && a.kind == AccessKind::Read)
                .map(|a| a.occurrence),
            read
        );
    }
}

#[test]
fn knowing_the_sc_address_does_not_prove_store_success() {
    for (word, byte_len) in [(0xe001_fff8, 4), (0xf001_fff8, 8)] {
        let f = facts(word);
        let [r] = &f.static_references[..] else {
            panic!()
        };
        assert_eq!(
            (r.target, r.kind, r.occurrence),
            (
                Memory {
                    address: u64::MAX - 7,
                    byte_len
                },
                K::Write,
                O::Conditional
            )
        );
    }
}

#[test]
fn explicit_base_values_wrap_at_the_64_bit_boundary() {
    let L::Memory(left) = loc(0x8881_ffff) else {
        panic!()
    };
    let L::Memory(right) = loc(0x9881_ffff) else {
        panic!()
    };
    assert_eq!(
        left.resolve(0),
        Some(Memory {
            address: u64::MAX,
            byte_len: 1
        })
    );
    assert_eq!(
        right.resolve(0),
        Some(Memory {
            address: u64::MAX - 3,
            byte_len: 4
        })
    );
    assert_eq!(
        left.resolve(1),
        Some(Memory {
            address: 0,
            byte_len: 4
        })
    );
}
