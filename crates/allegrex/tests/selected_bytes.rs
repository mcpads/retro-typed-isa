//! Little-endian diagrams in MIPS32 Vol. II, LWL/LWR and SWL/SWR.
//! PSPDEV VFPU instruction documentation, SVL.Q and SVR.Q select whole lanes.
use allegrex::{
    Allegrex as Cpu, AnalysisPoint, GeneralRegister, Location as L, Reference::Memory,
    VfpuPrefixState,
};
use typed_isa_core::{
    AccessKind, AccessOccurrence as O, ReferenceKind as K, StaticSemantics, StorageRelation as S,
};
fn facts(word: u32) -> allegrex::InstructionSemantics {
    Cpu::decode_with_semantics(
        &word.to_le_bytes(),
        &AnalysisPoint::new(0, VfpuPrefixState::inactive()),
    )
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
fn only_transferred_bytes_form_the_static_reference() {
    for (word, address, byte_len, kind) in [
        (0x8801_0001, 0, 2, K::Read),
        (0x9801_0001, 1, 3, K::Read),
        (0xa801_ffff, u32::MAX - 3, 4, K::Write),
        (0xb801_ffff, u32::MAX, 1, K::Write),
        (0xf401_0004, 0, 8, K::Write),
        (0xf401_0006, 4, 12, K::Write),
    ] {
        let f = facts(word);
        let [r] = &f.static_references[..] else {
            panic!()
        };
        assert_eq!(
            (r.target, r.kind),
            (Memory { address, byte_len }, kind),
            "{word:08x}"
        );
    }
    assert_eq!(
        Cpu::storage_relation(&loc(0x8801_0001), &loc(0x9801_0001)),
        S::Overlapping
    );
    assert_eq!(
        Cpu::storage_relation(&loc(0x8801_0003), &loc(0x9801_0000)),
        S::Same
    );
    assert_eq!(
        Cpu::storage_relation(&loc(0x8881_0001), &loc(0x9881_0001)),
        S::Overlapping
    );
}
#[test]
fn a_merge_can_replace_the_entire_register() {
    for (word, read) in [
        (0x8801_0003, None),
        (0x9801_0000, None),
        (0x8801_0001, Some(O::Always)),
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
fn vfpu_merge_elements_are_whole_words() {
    let L::Memory(left) = loc(0xf481_0004) else {
        panic!()
    };
    let L::Memory(right) = loc(0xf481_0006) else {
        panic!()
    };
    for base in 0x10..=0x13 {
        assert_eq!(
            left.resolve(base),
            Some(Memory {
                address: 0x10,
                byte_len: 8
            })
        );
        assert_eq!(
            right.resolve(base),
            Some(Memory {
                address: 0x14,
                byte_len: 12
            })
        );
    }
}
