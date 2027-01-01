//! NEC V30MZ hardware manual A13761EJ1V0UM00, pp. 15–16, 27–29, 40.
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
    ReferenceKind, StaticSemantics, TypedIsa,
};
use v30mz::{
    AnalysisPoint, CodeLocation, Flag, InstructionSemantics, InterruptState, Location as L,
    Register8, V30Mz, decode_bytes,
};

fn facts(bytes: &[u8]) -> InstructionSemantics {
    let at = AnalysisPoint::new(
        CodeLocation {
            seg: 0x3000,
            off: 0x400,
        },
        InterruptState::Enabled,
    );
    let d = V30Mz::decode_one(bytes, &at.location).unwrap();
    assert_eq!(d.source().as_slice(), bytes);
    V30Mz::semantics(d.instruction(), &at).unwrap()
}

#[test]
fn sign_extension_writes_only_the_high_half_on_both_processors() {
    // V Series Manual, CVTBW (p. 66) and CVTWL (p. 68). The low half
    // supplies the sign and remains intact. MZ retains both opcodes.
    use v30::{Register8 as B, Register16 as W, V30};
    let at = AnalysisPoint::new(CodeLocation { seg: 1, off: 0 }, InterruptState::Enabled);
    for (op, low, high) in [
        (0x98, L::Register8(B::AL), L::Register8(B::AH)),
        (0x99, L::Register16(W::AX), L::Register16(W::DX)),
    ] {
        let native = V30::decode_with_semantics(&[op], &at).unwrap().1;
        for f in [native, facts(&[op])] {
            let accesses = f.location_accesses;
            assert_eq!(accesses.len(), 2);
            for (kind, location) in [(Read, &low), (Write, &high)] {
                assert!(
                    accesses.iter().any(|a| a.kind == kind
                        && a.location == *location
                        && a.occurrence == Always),
                    "{op:02X} {accesses:?}"
                );
            }
        }
    }
}

#[test]
fn fpo1_keeps_the_encoding_and_successor_but_has_nop_effects() {
    // V Series pp. 83–84 describe the two forms. MZ pp. 15 and 40
    // explicitly disable the command, including operand addressing.
    for opcode in 0xd8..=0xdf {
        for m in 0..=255 {
            let len = match (m >> 6, m & 7) {
                (0, 6) | (2, _) => 4,
                (1, _) => 3,
                _ => 2,
            };
            let raw = [opcode, m, 1, 2];
            let bytes = &raw[..len];
            let f = facts(bytes);
            assert_eq!(
                f.control_flow.fallthrough.unwrap().location.off,
                0x400 + len as u16
            );
            assert!(
                f.location_accesses.is_empty() && f.static_references.is_empty(),
                "{bytes:02X?}"
            );
        }
    }
    for b in [&[0x36, 0xd8, 0x04][..], &[0xf0, 0xd8, 0x00]] {
        assert!(facts(b).location_accesses.is_empty());
    }
}

#[test]
fn shift_counts_use_five_bits_and_memory_writeback_includes_zero() {
    // p. 15. Count zero still writes memory. Z, P and S still change
    // for SHL, SHR and SARA. The direct reference and access must agree.
    for opcode in [0xc0, 0xc1] {
        for ext in [0, 1, 2, 3, 4, 5, 7] {
            for count in 0..=u8::MAX {
                let raw = [opcode, 0x06 + ext * 8, 0x34, 0x12, count];
                let f = facts(&raw);
                let base = facts(&[opcode, 0x06 + ext * 8, 0x34, 0x12, count % 32]);
                assert_eq!(f, base, "{raw:02X?}");
                for (kind, reference) in
                    [(Read, ReferenceKind::Read), (Write, ReferenceKind::Write)]
                {
                    assert!(
                        f.location_accesses
                            .iter()
                            .any(|a| matches!(a.location, L::Memory(_))
                                && a.kind == kind
                                && a.occurrence == Always),
                        "{raw:02X?}"
                    );
                    assert!(
                        f.static_references
                            .iter()
                            .any(|r| r.kind == reference && r.occurrence == Always),
                        "{raw:02X?}"
                    );
                }
                if ext >= 4 {
                    for flag in [Flag::Zero, Flag::Parity, Flag::Sign] {
                        assert!(
                            f.location_accesses
                                .iter()
                                .any(|a| a.location == L::Flag(flag)
                                    && a.kind == Write
                                    && a.occurrence == Always)
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn cl_can_select_zero_but_cannot_suppress_a_memory_write() {
    for opcode in [0xd2, 0xd3] {
        for ext in [0, 1, 2, 3, 4, 5, 7] {
            let f = facts(&[opcode, ext * 8 + 6, 0x34, 0x12]);
            assert!(
                f.location_accesses
                    .iter()
                    .any(|a| a.location == L::Register8(Register8::CL)
                        && a.kind == Read
                        && a.occurrence == Always)
            );
            assert!(
                f.location_accesses
                    .iter()
                    .any(|a| matches!(a.location, L::Memory(_))
                        && a.kind == Write
                        && a.occurrence == Always)
            );
            assert!(
                f.static_references
                    .iter()
                    .any(|r| r.kind == ReferenceKind::Write && r.occurrence == Always)
            );
            assert!(
                f.location_accesses
                    .iter()
                    .any(|a| a.location == L::Flag(Flag::Carry)
                        && a.kind == Write
                        && a.occurrence == Conditional)
            );
        }
    }
}

#[test]
fn locked_rcl_uses_the_address_even_if_cl_selects_zero() {
    use v30mz::{Register16, SegmentRegister};
    // BUSLOCK ROLC byte ptr ES:[BX+SI],CL. Both the read and the
    // writeback need the effective address for every value of CL.
    let f = facts(&[0xf0, 0x26, 0xd2, 0x10]);
    for (location, kind) in [
        (L::Register16(Register16::BX), Read),
        (L::Register16(Register16::SI), Read),
        (L::SegmentRegister(SegmentRegister::ES), Read),
        (L::Register8(Register8::CL), Read),
        (L::Flag(Flag::Carry), Read),
        (L::Flag(Flag::Overflow), Write),
        (L::BusLock, Write),
    ] {
        let occurrences: Vec<_> = f
            .location_accesses
            .iter()
            .filter(|a| a.location == location && a.kind == kind)
            .map(|a| a.occurrence)
            .collect();
        assert_eq!(occurrences, [Always], "{location:?}");
    }
    for kind in [Read, Write] {
        assert!(
            f.location_accesses
                .iter()
                .any(|a| matches!(a.location, L::Memory(_))
                    && a.kind == kind
                    && a.occurrence == Always)
        );
    }
}

#[test]
fn seven_prefixes_are_permitted_even_with_repetition() {
    let mut bytes = vec![0x36; 7];
    bytes.push(0xa4);
    let d = decode_bytes(&bytes).unwrap();
    assert_eq!(d.prefixes().as_slice().len(), 7);
    bytes.insert(0, 0x36);
    assert!(decode_bytes(&bytes).is_err());
}

#[test]
fn buslock_only_applies_to_external_transfers() {
    let locked = |b: &[u8]| {
        facts(b)
            .location_accesses
            .iter()
            .any(|a| a.location == L::BusLock)
    };
    assert!(!locked(&[0xf0, 0x90]));
    assert!(!locked(&[0xf0, 0x40]));
    assert!(locked(&[0xf0, 0x89, 0x07]));
    assert!(locked(&[0xf0, 0xe6, 0x80]));
}

#[test]
fn prepare_writes_the_saved_bp_and_one_word_per_effective_level() {
    use v30mz::{OffsetAddress, SegmentRegister, SegmentSelection};
    for raw in 0..=255 {
        let f = facts(&[0xc8, 0x34, 0x12, raw]);
        let mut sizes = Vec::new();
        for a in &f.location_accesses {
            if let L::Memory(m) = a.location
                && a.kind == Write
            {
                assert_eq!(a.occurrence, Always);
                assert_eq!(m.segment, SegmentSelection::Register(SegmentRegister::SS));
                let words = 1 + i16::from(raw % 32);
                assert_eq!(m.offset, OffsetAddress::StackRelative(-2 * words));
                sizes.push(m.byte_len);
            }
        }
        assert_eq!(sizes, [2 + 2 * (raw % 32)], "level byte {raw}");
    }
}

#[test]
fn pop_r_reads_the_discarded_word_too() {
    // A13761EJ1V0UM00 p. 15 requires eight memory cycles on this CPU.
    use v30mz::{MemoryLocation, OffsetAddress, SegmentRegister, SegmentSelection};
    for b in [&[0x61][..], &[0xf0, 0x61]] {
        let f = facts(b);
        let memory: Vec<_> = f
            .location_accesses
            .iter()
            .filter_map(|a| match a.location {
                L::Memory(m) => Some((a.kind, a.occurrence, m)),
                _ => None,
            })
            .collect();
        assert_eq!(
            memory,
            [(
                Read,
                Always,
                MemoryLocation {
                    segment: SegmentSelection::Register(SegmentRegister::SS),
                    offset: OffsetAddress::Stack,
                    byte_len: 16,
                }
            )]
        );
    }
}
