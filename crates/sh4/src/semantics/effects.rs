//! SH-4 REJ09B0318-0600 §§3, 4 and 9.28–9.29.
use super::*;
use crate::Sh4Pr1Sz0;

// §§3.2, 4.6.3 and 9.74. Count 32-byte blocks within each 64 MiB
// area, using the parity of the block number to select QACR0/1.
#[kani::proof]
fn cache_and_queue_addresses() {
    let rn: u32 = kani::any();
    let mmucr: u32 = kani::any();
    let q0: u32 = kani::any();
    let q1: u32 = kani::any();
    let r = GeneralRegisterLocation::Primary(Register::R1);
    let m = |addressing| MemoryLocation {
        addressing,
        byte_len: 32,
    };
    let cache = m(Addressing::CacheBlock(r));
    let sq = m(Addressing::StoreQueueDestination(r));
    let old = m(Addressing::EvictedCacheBlock(r));
    let block = rn / 32;
    let cached = rn < 0xa000_0000 || (0xc000_0000..0xe000_0000).contains(&rn);
    assert_eq!(cache.cache_block_start(rn), cached.then_some(32 * block));
    let dest = sq.store_queue_destination(rn, mmucr, [q0, q1]);
    if (0xe000_0000..0xe400_0000).contains(&rn) && rn % 4 == 0 && mmucr % 2 == 0 {
        let q = if block % 2 == 0 { q0 } else { q1 };
        let area = (q / 4) % 8;
        let index = block % (1 << 21);
        assert_eq!(dest, Some((area << 26) + index * 32));
    } else {
        assert!(dest.is_none());
    }
    // Neither address is a substitute for the displaced line's tag.
    assert!(old.cache_block_start(rn).is_none());
    assert!(old.store_queue_destination(rn, mmucr, [q0, q1]).is_none());
}

#[kani::proof]
#[kani::unwind(3)]
fn double_lanes() {
    let n = kani::any::<u8>() & 14;
    let r = DoubleRegister::new(n).unwrap();
    let (bank, lanes) = if kani::any() {
        (FloatBank::Primary, FloatLaneBank::Primary)
    } else if kani::any() {
        (FloatBank::Alternate, FloatLaneBank::Extended)
    } else {
        (FloatBank::Unknown, FloatLaneBank::CurrentUnknown)
    };
    let at =
        AnalysisPoint::for_profile::<Sh4Pr1Sz0>(kani::any(), GeneralRegisterBank::Unknown, bank);
    let store = kani::any();
    let mut facts = Vec::with_capacity(2);
    if store {
        write_double(&mut facts, at, r);
    } else {
        read_double(&mut facts, at, r);
    }
    assert_eq!(facts.len(), 2);
    let mut seen = 0;
    for a in &facts {
        assert_eq!(a.kind == AccessKind::Write, store);
        assert_eq!(a.occurrence, AccessOccurrence::Always);
        let Location::FloatLane { bank, index } = a.location else {
            panic!("expected DR lane")
        };
        assert_eq!(bank, lanes);
        assert!(index == n || index == n + 1);
        seen |= if index == n { 1 } else { 2 };
    }
    assert_eq!(seen, 3);
}
