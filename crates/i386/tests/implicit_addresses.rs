//! Intel 80386 PRM §§3.6 and 17.1, and XLAT (p.410).
use i386::{
    AddressSize::{Bits16, Bits32},
    AnalysisPoint, CodeLocation,
    CodeMode::{self, Code16, Code32},
    GeneralRegister as G, I386Code16, I386Code32, InstructionSemantics, InterruptState, Location,
    MemoryExtent, MemoryLocation,
    MemoryWidth::*,
    OffsetAddress,
    Register16::Bx,
    Register32::Ebx,
    SegmentRegister::*,
    SegmentSelection::{self, CurrentCode, Register},
    decode_bytes,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
    StaticSemantics, StorageRelation,
};

fn facts(mode: CodeMode, bytes: &[u8], cs: u16) -> InstructionSemantics {
    let i = decode_bytes(bytes, mode).unwrap().into_instruction();
    let at = AnalysisPoint::new(
        CodeLocation::new(cs, 0x400),
        InterruptState::Enabled,
        Bits32,
    );
    match mode {
        Code16 => I386Code16::semantics(&i, &at),
        Code32 => I386Code32::semantics(&i, &at),
    }
    .unwrap()
}

const SEGMENTS: [(Option<u8>, SegmentSelection); 7] = [
    (None, Register(Ds)),
    (Some(0x26), Register(Es)),
    (Some(0x2e), CurrentCode(0x1b)),
    (Some(0x36), Register(Ss)),
    (Some(0x3e), Register(Ds)),
    (Some(0x64), Register(Fs)),
    (Some(0x65), Register(Gs)),
];

#[test]
fn xlat_table_lookup_tracks_address_size_independently_of_operand_size() {
    // EBX=0001_ffff, AL=01 produces offset 0000 at 16 bits and
    // 0002_0000 at 32 bits. EBX=0000_0001 instead permits equality.
    for mode in [Code16, Code32] {
        for op in [false, true] {
            for (segment, selection) in SEGMENTS {
                let views = [false, true].map(|wide| {
                    let mut bytes = Vec::from_iter(segment);
                    if op {
                        bytes.push(0x66);
                    }
                    if (mode == Code32) ^ wide {
                        bytes.push(0x67);
                    }
                    bytes.push(0xd7);
                    let f = facts(mode, &bytes, 0x1b);
                    let base = if wide {
                        G::Doubleword(Ebx)
                    } else {
                        G::Word(Bx)
                    };
                    assert!(f.location_accesses.iter().any(|a| a.kind == Read
                        && a.occurrence == Always
                        && a.location == Location::GeneralRegister(base)));
                    let mut reads = f
                        .location_accesses
                        .iter()
                        .filter(|a| a.kind == Read && matches!(a.location, Location::Memory(_)));
                    let read = reads.next().unwrap();
                    assert!(reads.next().is_none());
                    assert_eq!(read.occurrence, Always);
                    assert!(matches!(read.location, Location::Memory(MemoryLocation{segment,extent:MemoryExtent::Operand(Byte),..}) if segment==selection));
                    read.location.clone()
                });
                for (a, b) in [(0, 1), (1, 0)] {
                    assert_eq!(
                        I386Code16::storage_relation(&views[a], &views[b]),
                        StorageRelation::Unknown
                    );
                    assert_eq!(
                        I386Code32::storage_relation(&views[a], &views[b]),
                        StorageRelation::Unknown
                    );
                }
            }
        }
    }
}

#[test]
fn xlat_and_string_sources_retain_the_selected_code_segment() {
    // The same instruction bytes at different CS selectors cannot
    // establish identical memory. Descriptor bases might still alias.
    for mode in [Code16, Code32] {
        for op in [0xd7, 0x6e, 0x6f, 0xa4, 0xa5, 0xa6, 0xa7, 0xac, 0xad] {
            for cs in [0x1b, 0x23] {
                let f = facts(mode, &[0x2e, op], cs);
                assert!(
                    f.location_accesses.iter().any(|a| a.kind == Read
                        && matches!(a.location,
                    Location::Memory(MemoryLocation{segment:CurrentCode(s),..}) if s==cs)),
                    "{op:02x} {f:?}"
                );
            }
        }
    }
}

#[test]
fn string_segments_sizes_directions_and_repeat_gates_are_independent() {
    for mode in [Code16, Code32] {
        for op in [false, true] {
            for addr in [false, true] {
                for (prefix, source) in SEGMENTS {
                    for code in [
                        0x6c, 0x6d, 0x6e, 0x6f, 0xa4, 0xa5, 0xa6, 0xa7, 0xaa, 0xab, 0xac, 0xad,
                        0xae, 0xaf,
                    ] {
                        let comparison = matches!(code, 0xa6 | 0xa7 | 0xae | 0xaf);
                        for rep in [None, Some(0xf3), Some(0xf2)] {
                            if rep == Some(0xf2) && !comparison {
                                continue;
                            }
                            let mut bytes = Vec::from_iter(rep);
                            bytes.extend(prefix);
                            if op {
                                bytes.push(0x66);
                            }
                            if addr {
                                bytes.push(0x67);
                            }
                            bytes.push(code);
                            let f = facts(mode, &bytes, 0x1b);
                            let size = if (mode == Code32) ^ addr {
                                Bits32
                            } else {
                                Bits16
                            };
                            let width = if code & 1 == 0 {
                                Byte
                            } else if (mode == Code32) ^ op {
                                Doubleword
                            } else {
                                Word
                            };
                            let when = if rep.is_some() { Conditional } else { Always };
                            let mut expected = Vec::new();
                            if matches!(code, 0x6e | 0x6f | 0xa4..=0xa7 | 0xac | 0xad) {
                                expected.push((Read, source, OffsetAddress::StringSource(size)));
                            }
                            if !matches!(code, 0x6e | 0x6f | 0xac | 0xad) {
                                expected.push((
                                    if comparison { Read } else { Write },
                                    Register(Es),
                                    OffsetAddress::StringDestination(size),
                                ));
                            }
                            for a in &f.location_accesses {
                                if let Location::Memory(m) = a.location {
                                    let index = expected
                                        .iter()
                                        .position(|x| *x == (a.kind, m.segment, m.offset))
                                        .unwrap_or_else(|| panic!("{bytes:02x?} {a:?}"));
                                    expected.swap_remove(index);
                                    assert_eq!(m.extent, MemoryExtent::Operand(width));
                                    assert_eq!(a.occurrence, when);
                                }
                            }
                            assert!(expected.is_empty(), "{bytes:02x?} missing {expected:?}");
                        }
                    }
                }
            }
        }
    }
}
