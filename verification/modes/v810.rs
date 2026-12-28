//! NEC U10082E §3.2. Mask the address after adding disp16. For each
//! common register, all residues mod 4 decide ordinary data aliases.
use typed_isa_core::{
    StaticSemantics,
    StorageRelation::{self, *},
};
use v810::{AddressSpace, Location, MemoryLocation as Memory, Register, V810};

fn consensus(n: u32, mut at: impl FnMut(u32) -> StorageRelation) -> StorageRelation {
    let first = at(0);
    if (1..n).all(|i| at(i) == first) {
        first
    } else {
        Unknown
    }
}

fn start(m: Memory, raw_base: u32) -> u32 {
    let value = raw_base.wrapping_add_signed(i32::from(m.displacement));
    let bytes = u32::from(m.byte_len);
    value / bytes * bytes
}

fn relation(a: Memory, b: Memory) -> StorageRelation {
    consensus(if a.base == Register::ZERO { 1 } else { 4 }, |raw| {
        let x = start(a, raw);
        let y = start(b, raw);
        if x == y && a.byte_len == b.byte_len {
            return Same;
        }
        for i in 0..a.byte_len {
            for j in 0..b.byte_len {
                if x + u32::from(i) == y + u32::from(j) {
                    return Overlapping;
                }
            }
        }
        Disjoint
    })
}

#[test]
fn aligned_operands_with_common_base() {
    let mut failures = [0; 4];
    let mut first = None;
    for space in [AddressSpace::Memory, AddressSpace::Io] {
        for base in [Register::ZERO, Register::new(31).unwrap()] {
            for left in [1, 2, 4] {
                for right in [1, 2, 4] {
                    let a = Memory {
                        base,
                        space,
                        displacement: 0,
                        byte_len: left,
                    };
                    for displacement in i16::MIN..=i16::MAX {
                        let b = Memory {
                            base,
                            space,
                            displacement,
                            byte_len: right,
                        };
                        let wanted = relation(a, b);
                        let got =
                            V810::storage_relation(&Location::Memory(a), &Location::Memory(b));
                        if got != wanted {
                            failures[match wanted {
                                Same => 0,
                                Overlapping => 1,
                                Disjoint => 2,
                                Unknown => 3,
                            }] += 1;
                            first.get_or_insert((a, b, wanted, got));
                        }
                    }
                }
            }
        }
    }
    assert_eq!(failures, [0; 4], "{first:?}");
}

// Fig. 7-2 places the first data word at SA and the last tag at
// SA+1532. Use a start near the 32-bit boundary and check by byte.
#[test]
fn command_area_uses_the_high_24_bits() {
    let base = Register::new(14).unwrap();
    let cache = Location::CacheImage(base);
    let sa = 0xffff_ff00u32;
    for byte_len in [1, 2, 4] {
        for displacement in i16::MIN..=i16::MAX {
            let m = Memory {
                base,
                space: AddressSpace::Memory,
                displacement,
                byte_len,
            };
            let expected = consensus(256, |i| {
                let addr = start(m, sa + i);
                if (0..byte_len).any(|n| (addr + u32::from(n)).wrapping_sub(sa) < 1536) {
                    Overlapping
                } else {
                    Disjoint
                }
            });
            let data = Location::Memory(m);
            assert_eq!(V810::storage_relation(&cache, &data), expected, "{m:?}");
            assert_eq!(V810::storage_relation(&data, &cache), expected);
            let io = Location::Memory(Memory {
                space: AddressSpace::Io,
                ..m
            });
            assert_eq!(V810::storage_relation(&cache, &io), Disjoint);
        }
    }
    use v810::BitStringMemory::{Destination, Source};
    for other in [
        Location::BitStringMemory(Source),
        Location::BitStringMemory(Destination),
        Location::CacheImage(Register::new(15).unwrap()),
    ] {
        assert_eq!(V810::storage_relation(&cache, &other), Unknown);
    }
    assert_eq!(V810::storage_relation(&cache, &cache), Same);
    assert_eq!(
        V810::storage_relation(&cache, &Location::InstructionCache),
        Disjoint
    );
}
