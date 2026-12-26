//! Intel 80386 PRM (1986), BIT[...], p. 252, and BT, BTC, BTR, BTS,
//! pp. 267–274. A register offset selects the word or doubleword
//! containing a bit. An immediate selects a bit inside the addressed unit.

use i386::{
    AddressSize, AnalysisPoint, CodeLocation, GeneralRegister as G, I386Code32,
    InstructionSemantics, InterruptState, Location as L, MemoryExtent, MemoryLocation, MemoryWidth,
    OffsetAddress, Reference, Register16, Register32, SegmentRegister, SegmentSelection,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
    ReferenceKind, StaticSemantics, StorageRelation,
};

fn facts(bytes: &[u8]) -> InstructionSemantics {
    let at = AnalysisPoint::new(
        CodeLocation::new(8, 0x2000),
        InterruptState::Enabled,
        AddressSize::Bits32,
    );
    let (d, f) = I386Code32::decode_with_semantics(bytes, &at).unwrap();
    assert_eq!(d.source().as_slice(), bytes);
    f
}

fn operand(address16: bool, word: bool, opcode: u8, reg: u8) -> Vec<u8> {
    let mut b = vec![0x64]; // FS
    if word {
        b.push(0x66);
    }
    if address16 {
        b.push(0x67);
    }
    b.extend([
        0x0f,
        opcode,
        (reg << 3) | if address16 { 6 } else { 5 },
        0x34,
        0x12,
    ]);
    if !address16 {
        b.extend([0, 0]);
    }
    b
}

fn transfer(f: &InstructionSemantics, width: MemoryWidth, modifies: bool) -> MemoryLocation {
    let transfers: Vec<_> = f
        .location_accesses
        .iter()
        .filter_map(|a| match a.location {
            L::Memory(m) => Some((a.kind, a.occurrence, m)),
            _ => None,
        })
        .collect();
    let m = transfers[0].2;
    assert_eq!(m.segment, SegmentSelection::Register(SegmentRegister::Fs));
    assert_eq!(m.extent, MemoryExtent::Operand(width));
    assert_eq!(transfers.len(), if modifies { 2 } else { 1 });
    assert!(transfers.contains(&(Read, Always, m)));
    assert_eq!(transfers.contains(&(Write, Always, m)), modifies);
    m
}

#[test]
fn a_register_selects_a_signed_offset_even_with_an_absolute_base() {
    for word in [true, false] {
        let width = if word {
            MemoryWidth::Word
        } else {
            MemoryWidth::Doubleword
        };
        for addr16 in [true, false] {
            for op in [0xa3, 0xab, 0xb3, 0xbb] {
                let mut offsets = Vec::new();
                for r in 0..8 {
                    let b = operand(addr16, word, op, r);
                    let f = facts(&b);
                    let index = if word {
                        G::Word(Register16::from_index(r).unwrap())
                    } else {
                        G::Doubleword(Register32::from_index(r).unwrap())
                    };
                    for l in [
                        L::GeneralRegister(index),
                        L::SegmentRegister(SegmentRegister::Fs),
                    ] {
                        assert!(
                            f.location_accesses.iter().any(|a| a.location == l
                                && a.kind == Read
                                && a.occurrence == Always)
                        );
                    }
                    let m = transfer(&f, width, op != 0xa3);
                    assert!(f.static_references.is_empty(), "{b:02x?}");
                    let OffsetAddress::BitString {
                        base,
                        index: observed,
                    } = m.offset
                    else {
                        panic!("missing bit offset for {b:02x?}")
                    };
                    assert_eq!(observed, index);
                    match (addr16, base) {
                        (
                            true,
                            i386::EffectiveAddress::Bits16 {
                                base: i386::Address16Base::Direct,
                                displacement: i386::Displacement::AbsoluteWord(0x1234),
                            },
                        )
                        | (
                            false,
                            i386::EffectiveAddress::Bits32 {
                                base: None,
                                index: None,
                                displacement: i386::Displacement::AbsoluteDoubleword(0x1234),
                                ..
                            },
                        ) => {}
                        _ => panic!("wrong bit-string base: {base:?}"),
                    }
                    for earlier in &offsets {
                        assert_eq!(
                            I386Code32::storage_relation(&L::Memory(m), &L::Memory(*earlier)),
                            StorageRelation::Unknown
                        );
                    }
                    offsets.push(m);
                }
            }
        }
    }
}

#[test]
fn immediate_bit_selection_preserves_the_addressed_unit() {
    for word in [true, false] {
        let width = if word {
            MemoryWidth::Word
        } else {
            MemoryWidth::Doubleword
        };
        for addr16 in [true, false] {
            for reg in 4..=7 {
                for bit in [0, 15, 16, 31, 32, 255] {
                    let mut b = operand(addr16, word, 0xba, reg);
                    b.push(bit);
                    let f = facts(&b);
                    let m = transfer(&f, width, reg != 4);
                    assert!(matches!(m.offset, OffsetAddress::Effective(_)));
                    assert_eq!(f.static_references.len(), if reg == 4 { 1 } else { 2 });
                    for kind in [ReferenceKind::Read, ReferenceKind::Write] {
                        assert_eq!(
                            f.static_references.iter().any(|r| r.kind == kind
                                && r.target
                                    == Reference::Memory {
                                        segment: m.segment,
                                        offset: 0x1234,
                                        width
                                    }
                                && r.occurrence == Always),
                            kind == ReferenceKind::Read || reg != 4
                        );
                    }
                }
            }
        }
    }
}
