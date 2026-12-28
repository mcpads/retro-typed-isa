//! ARM DDI 0100I A5.4. Increasing memory addresses correspond to
//! increasing selected register numbers even when writeback subtracts.
use super::*;

#[kani::proof]
#[kani::unwind(18)]
fn packed_registers() {
    let mask: u16 = kani::any();
    let mut seen = 0u16;
    for reg in registers_from_bits(mask) {
        let bit = 1u16 << reg.index();
        assert!(seen < bit);
        seen |= bit;
    }
    assert_eq!(seen, mask);
}

// ARM DDI 0100I A5.4. Independently number words relative to the
// incoming base. Only with the same base does translation preserve overlap.
#[kani::proof]
fn block_intersections() {
    use BlockAddressing::*;
    let base = RegisterLocation::Unbanked(Register::new(4).unwrap());
    let block = || {
        let count = i32::from(kani::any::<u8>() % 16 + 1);
        let (addressing, lo, hi) = match kani::any::<u8>() & 3 {
            0 => (IncrementAfter, 0, count - 1),
            1 => (IncrementBefore, 1, count),
            2 => (DecrementAfter, 1 - count, 0),
            _ => (DecrementBefore, -count, -1),
        };
        let m = MemoryLocation {
            address: MemoryAddress::ArmBlock { base, addressing },
            width: MemoryWidth::Known(count as u8 * 4),
        };
        (m, lo, hi)
    };
    let (a, first, last) = block();
    let (b, lo, hi) = block();
    let expected = if lo == first && hi == last {
        StorageRelation::Same
    } else if last < lo || hi < first {
        StorageRelation::Disjoint
    } else {
        StorageRelation::Overlapping
    };
    assert_eq!(memory_relation(a, b), expected);
    assert_eq!(memory_relation(b, a), expected);
}
