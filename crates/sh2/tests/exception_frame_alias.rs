//! SH-1/SH-2/SH-DSP Software Manual REJ09B0171-0500O, §§6.1.51 and 6.1.69.
//! https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=245
//! https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=278
use sh2::{Location, Sh2};
use typed_isa_core::{AccessKind, AccessOccurrence, StaticSemantics, StorageRelation};

fn frame(word: u16, kind: AccessKind) -> Location {
    let (_, facts) = Sh2::decode_with_semantics(&word.to_be_bytes(), &0x1000).unwrap();
    let mut frames = facts
        .location_accesses
        .iter()
        .filter(|a| a.kind == kind && matches!(a.location, Location::Memory(m) if m.byte_len == 8));
    let access = frames.next().unwrap();
    assert_eq!(access.occurrence, AccessOccurrence::Always);
    assert!(frames.next().is_none());
    access.location
}

#[test]
fn trap_push_and_return_pop_do_not_name_the_same_incoming_sp_bytes() {
    // Two alternative instructions, with the same incoming R15 in both.
    // TRAPA writes [R15-8,R15). RTE reads [R15,R15+8).
    let push = frame(0xc320, AccessKind::Write);
    let pop = frame(0x002b, AccessKind::Read);
    for (a, b) in [(push, pop), (pop, push)] {
        assert_eq!(Sh2::storage_relation(&a, &b), StorageRelation::Disjoint);
        assert_eq!(Sh2::storage_relation(&a, &a), StorageRelation::Same);
    }
    // The vector number changes the handler lookup, never the stack address.
    assert_eq!(push, frame(0xc3ff, AccessKind::Write));
}

#[test]
fn returning_after_a_push_uses_the_changed_stack_pointer() {
    let Location::Memory(push) = frame(0xc320, AccessKind::Write) else {
        unreachable!()
    };
    let Location::Memory(pop) = frame(0x002b, AccessKind::Read) else {
        unreachable!()
    };
    // Each pair is (R15 before TRAPA, saved PC address). Include a
    // frame that is longword aligned but not eight-byte aligned.
    for (entry, saved_pc) in [
        (0x0600_1000, 0x0600_0ff8),
        (0x0600_1004, 0x0600_0ffc),
        (4, 0xffff_fffc),
        (0, 0xffff_fff8),
    ] {
        assert_eq!(push.exception_frame_start(entry), Some(saved_pc));
        assert_eq!(pop.exception_frame_start(entry), Some(entry));
        assert_eq!(pop.exception_frame_start(saved_pc), Some(saved_pc));
    }
}

#[test]
fn vector_and_nonframe_widths_cannot_supply_a_stack_address() {
    let Location::Memory(push) = frame(0xc320, AccessKind::Write) else {
        unreachable!()
    };
    for other in [
        sh2::MemoryLocation {
            byte_len: 4,
            ..push
        },
        sh2::MemoryLocation {
            addressing: sh2::Addressing::TrapVector(0x20),
            byte_len: 4,
        },
    ] {
        assert_eq!(other.exception_frame_start(0x1000), None);
        assert_eq!(
            Sh2::storage_relation(&Location::Memory(push), &Location::Memory(other)),
            StorageRelation::Unknown
        );
    }
}
