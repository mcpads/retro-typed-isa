//! CPU900H §§3.1, 4(8) and TMP95C061B §§2.2, 3.2. Project each
//! byte on A0..A23. The 8/16-bit encoding width does not constrain
//! subsequent data bytes. Machine-specific mappings are out of scope.
use tlcs900h::{AnalysisPoint, Location as L, Reference, Tlcs900H};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
    ReferenceKind, StaticSemantics,
    StorageRelation::*,
};

const TOP: u32 = 1 << 24;
fn words() -> impl Iterator<Item = (L, Vec<u32>, Vec<u32>)> {
    let mut cases = Vec::new();
    for (bytes, max) in [(1usize, 0xffu32), (2, 0xffff), (3, TOP - 1)] {
        for addr in (0..4).chain(max - 3..=max) {
            for (size, n) in [(0, 1u32), (0x10, 2), (0x20, 4)] {
                for load in [false, true] {
                    for reg in 0..8 {
                        let start = if load { 0xc0 + size } else { 0xf0 };
                        let last = if load { 0x20 + reg } else { 0x40 + size + reg };
                        let mut raw = vec![start + bytes as u8 - 1];
                        raw.extend_from_slice(&addr.to_le_bytes()[..bytes]);
                        raw.push(last);
                        let (d, f) =
                            Tlcs900H::decode_with_semantics(&raw, &AnalysisPoint::new(0x40_0000))
                                .unwrap();
                        assert_eq!(d.source().as_slice(), raw);
                        let mut memory = f
                            .location_accesses
                            .iter()
                            .filter(|a| matches!(a.location, L::Memory(_)));
                        let a = memory.next().unwrap();
                        assert!(memory.next().is_none());
                        assert_eq!(a.kind, if load { Read } else { Write });
                        assert!(matches!(a.location,L::Memory(m) if u32::from(m.byte_len)==n));
                        let expected = (addr..addr + n).map(|b| b % TOP).collect();
                        let got = f
                            .static_references
                            .into_iter()
                            .flat_map(|r| {
                                let Reference::Memory { address, byte_len } = r.target else {
                                    panic!("memory reference expected")
                                };
                                assert_ne!(byte_len, 0);
                                assert_eq!(
                                    r.kind,
                                    if load {
                                        ReferenceKind::Read
                                    } else {
                                        ReferenceKind::Write
                                    }
                                );
                                assert_eq!(r.occurrence, Always);
                                address..address + u32::from(byte_len)
                            })
                            .collect();
                        cases.push((a.location, expected, got));
                    }
                }
            }
        }
    }
    assert_eq!(cases.len(), 3 * 8 * 3 * 2 * 8);
    cases.into_iter()
}

#[test]
fn direct_references_cover_each_byte_exactly_once() {
    let wrong = words().filter(|(_, expected, got)| expected != got).count();
    assert_eq!(wrong, 0);
}

#[test]
fn aliases_compare_wrapped_addresses() {
    let all = words().collect::<Vec<_>>();
    let mut wrong = 0;
    for (a, x, _) in &all {
        for (b, y, _) in &all {
            let want = if x == y {
                Same
            } else if x.iter().any(|byte| y.contains(byte)) {
                Overlapping
            } else {
                Disjoint
            };
            let got = Tlcs900H::storage_relation(a, b);
            if got != want {
                if wrong == 0 {
                    eprintln!("{a:?} {b:?} need {want:?} got {got:?}");
                }
                wrong += 1;
            }
        }
    }
    assert_eq!(wrong, 0);
}
