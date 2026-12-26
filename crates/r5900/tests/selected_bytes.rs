//! EE Core Instruction Set Manual, LQ/SQ and the little-endian
//! LWL/LWR, LDL/LDR, SWL/SWR and SDL/SDR diagrams.
use r5900::{AnalysisPoint, GeneralRegister, Location as L, R5900 as Cpu, Reference::Memory};
use typed_isa_core::{
    AccessKind, AccessOccurrence as O, ReferenceKind as K, StaticSemantics, StorageRelation as S,
};
fn facts(word: u32) -> r5900::InstructionSemantics {
    Cpu::decode_with_semantics(&word.to_le_bytes(), &AnalysisPoint::new(0))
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
fn quadword_addresses_drop_the_low_four_bits_after_addition() {
    for off in 0..16 {
        for (op, kind) in [(0x7801_fff0, K::Read), (0x7c01_fff0, K::Write)] {
            let f = facts(op | off);
            let [r] = &f.static_references[..] else {
                panic!()
            };
            assert_eq!(
                (r.target, r.kind),
                (
                    Memory {
                        address: 0xffff_fff0,
                        byte_len: 16
                    },
                    kind
                )
            );
            assert_eq!(
                Cpu::storage_relation(&loc(op | off), &loc(0x7801_fff0)),
                S::Same
            );
        }
    }
    assert_eq!(
        Cpu::storage_relation(&loc(0x7881_0000), &loc(0x7c81_000f)),
        S::Unknown
    );
}

#[test]
fn left_and_right_select_distinct_lanes() {
    for (word, address, byte_len, kind) in [
        (0x8801_0001, 0, 2, K::Read),
        (0x9801_0001, 1, 3, K::Read),
        (0xa801_ffff, u32::MAX - 3, 4, K::Write),
        (0xb801_ffff, u32::MAX, 1, K::Write),
        (0x6801_0003, 0, 4, K::Read),
        (0x6c01_0003, 3, 5, K::Read),
        (0xb001_0007, 0, 8, K::Write),
        (0xb401_0007, 7, 1, K::Write),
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
}
#[test]
fn an_entire_merge_does_not_read_the_old_value() {
    for (word, read) in [
        (0x8801_0003, None),
        (0x9801_0000, None),
        (0x6801_0001, Some(O::Always)),
        (0x6c81_0003, Some(O::Conditional)),
    ] {
        let f = facts(word);
        assert_eq!(
            f.location_accesses
                .iter()
                .find(
                    |a| matches!(a.location,L::General(g) if g.register==GeneralRegister::AT)
                        && a.kind == AccessKind::Read
                )
                .map(|a| a.occurrence),
            read
        );
    }
}

#[test]
fn the_effective_address_is_masked_after_base_addition_only_for_cpu_quadwords() {
    let L::Memory(cpu) = loc(0x7881_0003) else {
        panic!()
    };
    let L::Memory(vu) = loc(0xd881_0003) else {
        panic!()
    };
    assert_eq!(
        cpu.resolve(0x1e),
        Some(Memory {
            address: 0x20,
            byte_len: 16
        })
    );
    // VU User's Manual, LQC2 remarks. Misalignment faults are outside this query.
    assert_eq!(
        vu.resolve(0x1e),
        Some(Memory {
            address: 0x21,
            byte_len: 16
        })
    );
    assert_eq!(
        cpu.resolve(u32::MAX),
        Some(Memory {
            address: 0,
            byte_len: 16
        })
    );
}
