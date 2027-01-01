//! Gekko ch. 12 LSWI/STSWI, LSWX/STSWX, ECIWX/ECOWX, MFTB/MTSPR.
//! IBM 750CL table 2-19, independent GQR load and store types.
use powerpc_gekko_750cl::{
    self as p, AnalysisPoint as P, GeneralRegister as G, Location as L, PowerPc750Cl, PowerPcGekko,
    SpecialPurposeRegister as Spr, TimeBaseRegister as T,
};
use typed_isa_core::{
    AccessKind as K, AccessOccurrence as O, StaticSemantics, StorageRelation as S,
};
fn facts(w: u32) -> p::InstructionSemantics {
    let b = w.to_be_bytes();
    let a = PowerPcGekko::decode_with_semantics(&b, &P::new(0))
        .unwrap()
        .1;
    let b = PowerPc750Cl::decode_with_semantics(&b, &P::new(0))
        .unwrap()
        .1;
    assert_eq!(a, b);
    a
}
fn memory(w: u32) -> L {
    facts(w)
        .location_accesses
        .into_iter()
        .find(|a| matches!(a.location, L::Memory(_)))
        .unwrap()
        .location
}
fn relation(a: L, b: L, expected: S) {
    for (l, r) in [(a, b), (b, a)] {
        assert_eq!(
            PowerPc750Cl::storage_relation(&l, &r),
            expected,
            "{l:?} {r:?}"
        );
        assert_eq!(PowerPcGekko::storage_relation(&l, &r), expected);
    }
}
fn reg(i: u8) -> G {
    G::new(i).unwrap()
}
#[test]
fn loads_clear_unused_bytes_and_stores_read_only_requested_bytes() {
    for (word, bytes, kind) in [(0x7fe4_2caa, 8, K::Write), (0x7fe4_2daa, 5, K::Read)] {
        let f = facts(word);
        assert!(f.location_accesses.iter().any(|a| a.kind == kind
            && a.location
                == L::GeneralRegisterRange {
                    first: reg(31),
                    byte_len: bytes
                }));
        assert!(matches!(
            memory(word),
            L::Memory(p::MemoryLocation {
                width: p::MemoryWidth::Sequence(5),
                ..
            })
        ));
    }
}
#[test]
fn indexed_string_count_can_be_zero() {
    for w in [0x7cc7_442a, 0x7cc7_452a] {
        let f = facts(w);
        for required in [
            memory(w),
            L::GeneralRegisterRangeSelectedByXer { first: reg(6) },
        ] {
            assert!(
                f.location_accesses
                    .iter()
                    .any(|a| a.location == required && a.occurrence == O::Conditional)
            );
        }
    }
}
#[test]
fn a_range_of_one_full_gpr_is_that_register() {
    let g = L::GeneralRegister(reg(31));
    let range = |n| L::GeneralRegisterRange {
        first: reg(31),
        byte_len: n,
    };
    relation(g, range(4), S::Same);
    relation(g, range(3), S::Overlapping);
    relation(L::GeneralRegister(reg(0)), range(5), S::Overlapping);
    relation(L::GeneralRegister(reg(1)), range(5), S::Disjoint);
    relation(
        L::GeneralRegister(reg(1)),
        L::GeneralRegisterRangeSelectedByXer { first: reg(31) },
        S::Unknown,
    );
}
#[test]
fn time_base_read_and_write_selectors_alias_the_same_half() {
    for (half, rd, wr) in [
        (T::Lower, Spr::TimeBaseLowerRead, Spr::TimeBaseLowerWrite),
        (T::Upper, Spr::TimeBaseUpperRead, Spr::TimeBaseUpperWrite),
    ] {
        relation(L::TimeBase(half), L::SpecialPurposeRegister(rd), S::Same);
        relation(
            L::SpecialPurposeRegister(rd),
            L::SpecialPurposeRegister(wr),
            S::Same,
        );
    }
    relation(
        L::TimeBase(T::Lower),
        L::SpecialPurposeRegister(Spr::TimeBaseUpperRead),
        S::Disjoint,
    );
}
#[test]
fn external_word_transfers_read_the_resource_identifier() {
    for w in [0x7c03_226c, 0x7c03_236c] {
        assert!(facts(w).location_accesses.iter().any(|a| a.location
            == L::SpecialPurposeRegister(Spr::ExternalAccess)
            && a.kind == K::Read
            && a.occurrence == O::Always));
    }
}
#[test]
fn same_base_byte_sets_include_sequences_and_wrapping_offsets() {
    let word = memory(0x8023_fffc); // lwz r1,-4(r3)
    relation(word, memory(0xbbe3_fffc), S::Same); // lmw r31,-4(r3)
    relation(word, memory(0xa023_fffe), S::Overlapping);
    relation(word, memory(0x8023_0000), S::Disjoint);
    relation(word, memory(0x8024_fffc), S::Unknown);
    relation(memory(0x8023_0000), memory(0x7c20_182e), S::Same); // lwzx r1,0,r3
}
#[test]
fn a_gqr_has_independent_load_and_store_widths() {
    let pair = memory(0xe0230000);
    relation(pair, memory(0xe0238000), S::Overlapping);
    relation(pair, memory(0xe0231000), S::Unknown);
    relation(pair, memory(0xf0230000), S::Unknown);
    relation(pair, memory(0x80230000), S::Unknown);
    relation(pair, memory(0x80230008), S::Disjoint);
}

// IBM Gekko p. 2-7 and 750CL §2.1.1, performance monitor registers.
#[test]
fn user_monitor_reads_observe_the_corresponding_supervisor_registers() {
    use Spr::*;
    let pairs = [
        (UserMonitorModeControl0, MonitorModeControl0),
        (UserPerformanceMonitorCounter1, PerformanceMonitorCounter1),
        (UserPerformanceMonitorCounter2, PerformanceMonitorCounter2),
        (UserSampledInstructionAddress, SampledInstructionAddress),
        (UserMonitorModeControl1, MonitorModeControl1),
        (UserPerformanceMonitorCounter3, PerformanceMonitorCounter3),
        (UserPerformanceMonitorCounter4, PerformanceMonitorCounter4),
    ];
    for (i, (user, _)) in pairs.iter().enumerate() {
        for (j, (_, supervisor)) in pairs.iter().enumerate() {
            relation(
                L::SpecialPurposeRegister(*user),
                L::SpecialPurposeRegister(*supervisor),
                if i == j { S::Same } else { S::Disjoint },
            );
        }
    }
}

#[test]
fn boot_writes_to_unimplemented_sda_selectors_only_read_the_source() {
    // mtspr 943,r3 and mtspr 959,r3. Neither profile implements USDA or SDA.
    for word in [0x7c6f_eba6, 0x7c7f_eba6] {
        let f = facts(word);
        assert_eq!(f.location_accesses.len(), 1);
        let input = &f.location_accesses[0];
        assert_eq!(input.location, L::GeneralRegister(G::new(3).unwrap()));
        assert_eq!((input.kind, input.occurrence), (K::Read, O::Always));
    }
}

#[test]
fn cache_replacement_uses_the_old_tag_even_for_identical_selectors() {
    use p::{
        MemoryAddress::{BaseIndex, EvictedCacheBlock},
        MemoryLocation, MemoryWidth,
    };
    let block = |address| {
        L::Memory(MemoryLocation {
            address,
            width: MemoryWidth::CacheBlock,
        })
    };
    for (base, index, op) in [
        (None, reg(0), 0x7c00_07ec),
        (Some(reg(3)), reg(5), 0x7c03_2fec),
        (Some(reg(5)), reg(5), 0x7c05_2fec),
    ] {
        let selected = block(BaseIndex { base, index });
        let victim = block(EvictedCacheBlock { base, index });
        let stores: Vec<_> = facts(op)
            .location_accesses
            .into_iter()
            .filter(|a| matches!(a.location, L::Memory(_)))
            .map(|a| (a.location, a.kind, a.occurrence))
            .collect();
        assert_eq!(
            stores,
            [
                (selected, K::Write, O::Conditional),
                (victim, K::Write, O::Conditional)
            ]
        );
        relation(selected, selected, S::Same);
        relation(victim, victim, S::Unknown);
        relation(victim, selected, S::Unknown);
        relation(victim, memory(0x8063_0000), S::Unknown);
    }
}
