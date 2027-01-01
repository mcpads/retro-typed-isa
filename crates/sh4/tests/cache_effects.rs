//! SH-4 Software Manual REJ09B0318-0600, §§4.3, 4.6, 9.61, 9.70–9.72, 9.74 and 9.99.
//! https://www.renesas.com/en/document/mas/sh-4-software-manual#page=377
use sh4::{
    Addressing::{CacheBlock, EvictedCacheBlock, StoreQueueDestination},
    AnalysisPoint, FloatBank, GeneralRegisterBank, GeneralRegisterLocation, Location,
    MemoryLocation, Register, Sh4Pr0Sz0,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
    LocationAccess, StaticSemantics, StorageRelation,
};

fn point() -> AnalysisPoint {
    AnalysisPoint::for_profile::<Sh4Pr0Sz0>(0x1000, GeneralRegisterBank::Banked, FloatBank::Primary)
}

fn effects(word: u16) -> Vec<LocationAccess<Location>> {
    let at = point();
    let (_, facts) = Sh4Pr0Sz0::decode_with_semantics(&word.to_le_bytes(), &at).unwrap();
    let base = Location::General(at.general_register(Register::R1));
    assert!(facts.location_accesses.contains(&LocationAccess {
        location: base,
        kind: Read,
        occurrence: Always,
    }));
    facts.location_accesses
}

#[test]
fn purge_and_write_back_require_a_dirty_hit_before_writing_memory() {
    for word in [0x01a3, 0x01b3] {
        let a = effects(word);
        let mut writes = a
            .iter()
            .filter(|a| matches!(a.location, Location::Memory(_)));
        let wb = writes.next().unwrap();
        assert_eq!((wb.kind, wb.occurrence), (Write, Conditional), "{word:04x}");
        assert!(matches!(wb.location, Location::Memory(m) if m.byte_len == 32));
        assert!(writes.next().is_none());
        assert!(
            a.iter()
                .any(|a| matches!(a.location, Location::CacheLine(_)) && a.kind == Read)
        );
    }
}

#[test]
fn a_missed_cache_maintenance_request_cannot_kill_an_incoming_line() {
    for word in [0x0193, 0x01a3, 0x01b3] {
        let a = effects(word);
        let mut updates = a
            .iter()
            .filter(|a| matches!(a.location, Location::CacheLine(_)) && a.kind == Write);
        assert_eq!(
            updates.next().unwrap().occurrence,
            Conditional,
            "{word:04x}"
        );
        assert!(updates.next().is_none());
        if word == 0x0193 {
            assert!(!a.iter().any(|a| matches!(a.location, Location::Memory(_))));
        }
    }
}

fn r1() -> GeneralRegisterLocation {
    point().general_register(Register::R1)
}

#[test]
fn prefetch_can_fill_evict_a_dirty_line_or_drain_a_store_queue() {
    // §4.3.2, case 3c. Example on a direct-mapped OC with R1=8c00001c:
    // the fill reads 0c000000 and the old tag can send data to 0c004000.
    // §4.6.3. An SQ transfer is another possible path through this word.
    let a = effects(0x0183);
    let mut external = Vec::new();
    for access in &a {
        if let Location::Memory(m) = access.location {
            assert_eq!((m.byte_len, access.occurrence), (32, Conditional));
            external.push((access.kind, m.addressing));
        }
    }
    assert_eq!(external.len(), 3);
    let r = r1();
    assert!(external.contains(&(Read, CacheBlock(r))));
    assert!(external.contains(&(Write, EvictedCacheBlock(r))));
    assert!(external.contains(&(Write, StoreQueueDestination(r))));
    for (location, kind) in [
        (Location::CacheLine(r), Read),
        (Location::CacheLine(r), Write),
        (Location::Ccr, Read),
        (Location::Mmucr, Read),
        (Location::Tlb, Read),
        (Location::StoreQueue(r), Read),
        (Location::Qacr(r), Read),
    ] {
        assert!(a.contains(&LocationAccess {
            location,
            kind,
            occurrence: Conditional
        }));
    }
}

fn block(addressing: sh4::Addressing) -> MemoryLocation {
    MemoryLocation {
        addressing,
        byte_len: 32,
    }
}

#[test]
fn tas_purges_the_addressed_line_but_movca_can_replace_a_different_line() {
    // The bus operation can be skipped. The architectural scalar transfer cannot.
    for (word, rn, width, returned, start) in [
        (0x411b, 0x8c00_001f, 1, CacheBlock(r1()), Some(0x8c00_0000)),
        (0x01c3, 0x8c00_001c, 4, EvictedCacheBlock(r1()), None),
    ] {
        let accesses = effects(word);
        let mut memory = Vec::new();
        let mut line = Vec::new();
        for a in accesses {
            match a.location {
                Location::Memory(m) => memory.push((m, a.kind, a.occurrence)),
                Location::CacheLine(r) => line.push((r, a.kind, a.occurrence)),
                _ => {}
            }
        }
        let scalar = MemoryLocation {
            addressing: sh4::Addressing::Register(r1()),
            byte_len: width,
        };
        assert_eq!(line.len(), 2);
        for kind in [Read, Write] {
            assert!(line.contains(&(r1(), kind, Conditional)));
        }
        assert!(memory.contains(&(scalar, Write, Always)));
        if width == 1 {
            assert!(memory.contains(&(scalar, Read, Always)));
        }
        assert!(memory.contains(&(block(returned), Write, Conditional)));
        assert_eq!(memory.len(), if width == 1 { 3 } else { 2 });
        assert_eq!(block(returned).cache_block_start(rn), start);
    }
}

#[test]
fn only_a_requested_cache_block_uses_the_aligned_effective_address() {
    let requested = block(CacheBlock(r1()));
    let victim = Location::Memory(block(EvictedCacheBlock(r1())));
    assert_eq!(
        Sh4Pr0Sz0::storage_relation(&victim, &victim),
        StorageRelation::Unknown
    );
    for (word, kind) in [(0x01b3, Write), (0x01a3, Write), (0x0183, Read)] {
        assert!(effects(word).contains(&LocationAccess {
            location: Location::Memory(requested),
            kind,
            occurrence: Conditional,
        }));
    }
    for (rn, start) in [
        (0x8c00_001c, Some(0x8c00_0000)),
        (0x001f, Some(0)),
        (0x0020, Some(0x0020)),
        (0xac00_001c, None),
        (0xe000_005c, None),
    ] {
        assert_eq!(requested.cache_block_start(rn), start);
    }
    for other in [
        block(EvictedCacheBlock(r1())),
        block(StoreQueueDestination(r1())),
        MemoryLocation {
            byte_len: 4,
            ..requested
        },
    ] {
        assert_eq!(other.cache_block_start(0x8c00_001c), None);
        assert_eq!(
            Sh4Pr0Sz0::storage_relation(&Location::Memory(requested), &Location::Memory(other)),
            StorageRelation::Unknown
        );
    }
}

#[test]
fn queue_selects_its_own_area_and_preserves_bit_five_of_the_destination() {
    let sq = block(StoreQueueDestination(r1()));
    // Vary QACR0 only, then bit 5 only. The ignored bits of both
    // controls and Rn[4:2] must not alter the external block.
    for (rn, qacr, expected) in [
        (0xe000_005c, [4, 0x10], 0x0400_0040),
        (0xe000_005c, [12, 0x10], 0x0c00_0040),
        (0xe000_007c, [12, 0x10], 0x1000_0060),
        (0xe000_0060, [0, 0xffff_fff3], 0x1000_0060),
        (0xe3ff_fffc, [0, 0x1c], 0x1fff_ffe0),
    ] {
        assert_eq!(sq.store_queue_destination(rn, 0x100, qacr), Some(expected));
        assert_eq!(sq.store_queue_destination(rn, 1, qacr), None);
    }
    for rn in [0x8c00_001c, 0xe000_0002, 0xe400_0000] {
        assert_eq!(sq.store_queue_destination(rn, 0, [4, 12]), None);
    }
    for other in [
        block(CacheBlock(r1())),
        block(EvictedCacheBlock(r1())),
        MemoryLocation { byte_len: 4, ..sq },
    ] {
        assert_eq!(other.store_queue_destination(0xe000_005c, 0, [4, 12]), None);
    }
}

#[test]
fn different_selectors_can_choose_the_same_queue_or_cache_index() {
    let r2 = point().general_register(Register::R2);
    for select in [Location::StoreQueue, Location::Qacr, Location::CacheLine] {
        let a = select(r1());
        let b = select(r2);
        assert_eq!(Sh4Pr0Sz0::storage_relation(&a, &a), StorageRelation::Same);
        assert_eq!(
            Sh4Pr0Sz0::storage_relation(&a, &b),
            StorageRelation::Unknown
        );
        let indirect = Location::Memory(block(sh4::Addressing::Register(r2)));
        assert_eq!(
            Sh4Pr0Sz0::storage_relation(&a, &indirect),
            StorageRelation::Unknown
        );
    }
}
