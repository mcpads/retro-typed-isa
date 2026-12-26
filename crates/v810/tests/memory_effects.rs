//! NEC U10082E §§3.1–3.2, ch. 4 and §5.2(6), SCH0/1 (pp. 86–89),
//! Tables 5-12 through 5-14. These are architectural accesses.
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
    StaticSemantics,
    StorageRelation::{Disjoint, Overlapping, Same},
};
use v810::{BitStringMemory, InstructionSemantics, Location, PswField, Register, V810};

fn facts(first: u16, second: i16) -> InstructionSemantics {
    let bytes = [first.to_le_bytes(), second.to_le_bytes()].concat();
    V810::decode_with_semantics(&bytes, &0x1000).unwrap().1
}

fn operand(first: u16, disp: i16) -> Location {
    facts(first, disp)
        .location_accesses
        .into_iter()
        .find(|a| matches!(a.location, Location::Memory(_)))
        .unwrap()
        .location
}

#[test]
fn overlap_uses_the_aligned_byte_sets_in_both_address_spaces() {
    // LD.B/H/W and IN.B/H/W. The base is r0. A word at -1 covers -4..=-1.
    for (byte, half, word) in [(0xc020, 0xc420, 0xcc20), (0xe020, 0xe420, 0xec20)] {
        for (a, x, b, y, expected) in [
            (word, -1, word, -4, Same),
            (word, -1, byte, -4, Overlapping),
            (word, -1, byte, 0, Disjoint),
            (word, 3, half, 1, Overlapping),
            (word, 3, half, 4, Disjoint),
            (half, 1, half, 0, Same),
        ] {
            let (l, r) = (operand(a, x), operand(b, y));
            assert_eq!(V810::storage_relation(&l, &r), expected, "{l:?} {r:?}");
            assert_eq!(V810::storage_relation(&r, &l), expected);
        }
    }
}

#[test]
fn bit_strings_use_memory_and_cannot_alias_ports() {
    let port = operand(0xec20, 0);
    for stream in [BitStringMemory::Source, BitStringMemory::Destination] {
        let memory = Location::BitStringMemory(stream);
        assert_eq!(V810::storage_relation(&memory, &port), Disjoint);
        assert_eq!(V810::storage_relation(&port, &memory), Disjoint);
    }
}

#[test]
fn length_zero_has_no_string_data_and_search_keeps_its_work_registers() {
    for sub in [0, 1, 2, 3, 8, 9, 10, 11, 12, 13, 14, 15] {
        let f = facts(0x7c00 | sub, 0);
        let access = |loc, kind| {
            f.location_accesses
                .iter()
                .find(|a| a.location == loc && a.kind == kind)
                .map(|a| a.occurrence)
        };
        let src = Location::BitStringMemory(BitStringMemory::Source);
        let dst = Location::BitStringMemory(BitStringMemory::Destination);
        assert_eq!(access(src, Read), Some(Conditional));
        for kind in [Read, Write] {
            assert_eq!(access(dst, kind), (sub >= 8).then_some(Conditional));
        }
        assert_eq!(
            access(Location::Register(Register::new(28).unwrap()), Read),
            Some(Always)
        );
        if sub < 4 {
            assert_eq!(access(Location::Psw(PswField::Zero), Write), Some(Always));
            for index in 27..=30 {
                let reg = Location::Register(Register::new(index).unwrap());
                assert_eq!(access(reg, Write), Some(Conditional));
                assert_eq!(
                    access(reg, Read),
                    Some(if index == 28 { Always } else { Conditional })
                );
            }
        }
    }
}
