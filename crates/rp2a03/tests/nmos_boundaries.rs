//! MOS MCS6500 Programming Manual (BRK, RTI) and NESdev Errata
//! (https://www.nesdev.org/wiki/Errata), pointer wrap on the NMOS 6502.
//! Unofficial forms follow the physical selectors in source_opcode_matrix
//! and https://www.masswerk.at/6502/6502_instruction_set.html.
use rp2a03::{
    InstructionSemantics, Location, MemoryAddress, RegisterLocation, Rp2A03, decode_bytes,
};
use typed_isa_core::{
    AccessKind, ControlAction, ControlBoundary, ReferenceKind, StaticSemantics, StorageRelation,
};

fn facts(bytes: &[u8]) -> InstructionSemantics {
    Rp2A03::semantics(&decode_bytes(bytes).unwrap(), &0x8000).unwrap()
}

fn reads(s: &InstructionSemantics) -> Vec<(u16, u8)> {
    s.static_references
        .iter()
        .filter(|r| r.kind == ReferenceKind::Read)
        .map(|r| (r.target.address, r.target.byte_len))
        .collect()
}

#[test]
fn brk_resumes_past_the_signature_byte_and_fetches_the_irq_vector() {
    let brk = decode_bytes(&[0]).unwrap();
    for pc in 0..=u16::MAX {
        let ControlAction::Boundary(ControlBoundary::Trap { resume, .. }) =
            brk.control_flow(pc).action
        else {
            panic!()
        };
        assert_eq!(resume, Some(pc.wrapping_add(2)));
    }
    assert_eq!(reads(&facts(&[0])), [(0xfffe, 2)]);
}

#[test]
fn pointer_references_wrap_within_the_page_before_indexing() {
    // All 256 absolute boundary pages, including page zero and $FF.
    for page in 0..=255 {
        let base = u16::from(page) << 8;
        assert_eq!(reads(&facts(&[0x6c, 0xfe, page])), [(base + 254, 2)]);
        let jump = facts(&[0x6c, 0xff, page]);
        assert_eq!(reads(&jump), [(base + 255, 1), (base, 1)]);
        let ptr = jump
            .location_accesses
            .iter()
            .find(|a| matches!(a.location, Location::Memory(MemoryAddress::Pointer { .. })))
            .unwrap()
            .location;
        for (byte, relation) in [
            (base + 255, StorageRelation::Overlapping),
            (base, StorageRelation::Overlapping),
            (base.wrapping_add(256), StorageRelation::Disjoint),
        ] {
            let other = Location::Memory(MemoryAddress::Direct(byte));
            assert_eq!(Rp2A03::storage_relation(&ptr, &other), relation);
            assert_eq!(Rp2A03::storage_relation(&other, &ptr), relation);
        }
    }

    // LDA, STA, and the physical SLO/ISC RMW selectors. One pointer
    // fetch even when the operand is both read and written.
    for op in [0xb1, 0x91, 0x13, 0xf3] {
        assert_eq!(reads(&facts(&[op, 0xff])), [(255, 1), (0, 1)]);
        assert_eq!(reads(&facts(&[op, 0xfe])), [(254, 2)]);
    }
    for op in [0xa1, 0x81, 0x03, 0xe3] {
        let f = facts(&[op, 0xff]);
        assert!(reads(&f).is_empty());
        assert_eq!(
            f.location_accesses
                .iter()
                .filter(|a| matches!(a.location, Location::Memory(MemoryAddress::Pointer { .. })))
                .count(),
            1
        );
    }
}

#[test]
fn immediate_lxa_and_xaa_can_depend_on_the_previous_accumulator() {
    for (selector, expected) in [(0xab, true), (0x8b, true), (0xa7, false)] {
        let s = facts(&[selector, 0x80]);
        assert_eq!(
            s.location_accesses
                .iter()
                .any(|a| a.kind == AccessKind::Read
                    && a.location == Location::Register(RegisterLocation::Accumulator)),
            expected
        );
    }
}
