// RGBDS gbz80(7), LDH [C],A and LDH A,[C]. Only FF00..FFFF is reachable.
use sm83::{Location as L, MemoryAddress as M, Sm83};
use typed_isa_core::{StaticSemantics, StorageRelation as S};

#[test]
fn c_selects_a_byte_in_the_high_page() {
    for opcode in [0xe2, 0xf2] {
        let (_, f) = Sm83::decode_with_semantics(&[opcode], &0x100).unwrap();
        let high = L::Memory(M::HighPageC);
        assert!(f.location_accesses.iter().any(|a| a.location == high));
        for addr in 0..=u16::MAX {
            let byte = L::Memory(M::Direct(addr));
            let expected = if addr >> 8 == 0xff {
                S::Unknown
            } else {
                S::Disjoint
            };
            assert_eq!(Sm83::storage_relation(&high, &byte), expected, "{addr:04x}");
            assert_eq!(Sm83::storage_relation(&byte, &high), expected, "{addr:04x}");
        }
    }
}
