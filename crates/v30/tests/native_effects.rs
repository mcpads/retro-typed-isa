//! NEC 16-Bit V Series Instruction User's Manual. IX, IY, DS0, DS1 and
//! AW correspond to SI, DI, DS, ES and AX in this profile.

use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{self, Always, Conditional},
    ReferenceKind, StaticReference, StaticSemantics, TypedIsa,
};
use v30::{
    AnalysisPoint, CodeLocation, EffectiveAddressBase as Base, Flag, InstructionSemantics,
    InterruptState, Location as L, MemoryLocation, OffsetAddress as O, Reference, Register8 as B,
    Register16 as W, SegmentRegister as S,
    SegmentSelection::{self as Seg, Register},
    V30,
};

fn facts(b: &[u8]) -> InstructionSemantics {
    let at = AnalysisPoint::new(
        CodeLocation {
            seg: 0x2200,
            off: 0x100,
        },
        InterruptState::Enabled,
    );
    let d = V30::decode_one(b, &at.location).unwrap();
    assert_eq!(d.source().as_slice(), b);
    assert_eq!(
        V30::encode_one(d.instruction(), &at.location)
            .unwrap()
            .as_slice(),
        b
    );
    V30::semantics(d.instruction(), &at).unwrap()
}
fn access(f: &InstructionSemantics, k: AccessKind, l: L) -> Option<AccessOccurrence> {
    let mut matches = f
        .location_accesses
        .iter()
        .filter(|a| a.location == l && a.kind == k);
    let first = matches.next().map(|a| a.occurrence);
    assert!(
        matches.next().is_none(),
        "{l:?} {k:?} has conflicting predicates"
    );
    first
}
fn mem(segment: Seg, offset: O, byte_len: u8) -> L {
    L::Memory(MemoryLocation {
        segment,
        offset,
        byte_len,
    })
}

#[test]
fn decimal_strings_only_store_into_the_fixed_destination() {
    // pp. 15, 157. The source can use a segment override. The destination
    // always uses DS1. CL selects the length, independently of DIR.
    let dst = mem(Register(S::ES), O::Register(W::DI), 1);
    for op in [0x20, 0x22, 0x26] {
        for (b, segment) in [
            (&[0x0f, op][..], Register(S::DS)),
            (&[0x36, 0x0f, op], Register(S::SS)),
            (&[0x2e, 0x0f, op], Seg::CurrentCode(0x2200)),
        ] {
            let f = facts(b);
            let src = mem(segment, O::Register(W::SI), 1);
            for l in [
                src.clone(),
                dst.clone(),
                L::Register16(W::SI),
                L::Register16(W::DI),
                L::Register8(B::CL),
            ] {
                assert_eq!(access(&f, Read, l), Some(Always));
            }
            assert_eq!(access(&f, Write, src), None);
            assert_eq!(
                access(&f, Write, dst.clone()),
                (op != 0x26).then_some(Always)
            );
            assert_eq!(access(&f, Read, L::Flag(Flag::Direction)), None);
            for reg in [W::SI, W::DI] {
                assert_eq!(access(&f, Write, L::Register16(reg)), None);
            }
        }
    }
}

#[test]
fn break_for_emulation_saves_the_native_frame_and_fetches_the_vector() {
    // pp. 43–44. BRKEM saves PSW, PS, PC and changes MD. The IF and TF
    // clears of an ordinary BRK are absent.
    for vector in 0..=255 {
        let f = facts(&[0x0f, 0xff, vector]);
        let offset = u16::from(vector) * 4;
        for l in [
            L::Flag(Flag::Mode),
            L::SegmentRegister(S::CS),
            L::SegmentRegister(S::SS),
            L::Register16(W::SP),
            mem(Seg::Zero, O::Direct(offset), 4),
        ] {
            assert_eq!(access(&f, Read, l), Some(Always));
        }
        assert_eq!(
            access(&f, Write, mem(Register(S::SS), O::StackRelative(-6), 6)),
            Some(Always)
        );
        assert_eq!(access(&f, Write, L::Register16(W::SP)), Some(Always));
        assert_eq!(access(&f, Write, L::Flag(Flag::Mode)), Some(Always));
        assert_eq!(access(&f, Write, L::ModeWriteEnable), Some(Always));
        assert_eq!(access(&f, Write, L::SegmentRegister(S::CS)), Some(Always));
        for flag in [Flag::Trap, Flag::InterruptEnable] {
            assert_eq!(access(&f, Write, L::Flag(flag)), None);
        }
        assert!(f.static_references.contains(&StaticReference {
            kind: ReferenceKind::Read,
            occurrence: Always,
            target: Reference::Memory {
                segment: Seg::Zero,
                offset,
                byte_len: 4
            },
        }));
    }
}

#[test]
fn bit_fields_transfer_words_and_advance_only_when_the_next_bit_reaches_sixteen() {
    // pp. 81–82, 92–93 and table 2-8 pp. 174–175. EXT reads one or two
    // words. INS performs a read and write for each affected word.
    for (op, index, base, segment) in [
        (0x31, W::DI, Base::Di, S::ES),
        (0x33, W::SI, Base::Si, S::DS),
    ] {
        let insert = op == 0x31;
        let first = mem(Register(segment), O::Register(index), 2);
        let next = mem(
            Register(segment),
            O::Effective {
                base,
                displacement: 2,
            },
            2,
        );
        for selector in 0..=16 {
            let indirect = selector == 16;
            let f = if indirect {
                facts(&[0x0f, op, 0xd1])
            } else {
                facts(&[0x0f, op + 8, 0xc1, selector])
            };
            for l in [
                L::Register16(index),
                L::SegmentRegister(segment),
                L::Register8(B::CL),
            ] {
                assert_eq!(access(&f, Read, l), Some(Always));
            }
            assert_eq!(access(&f, Write, L::Register8(B::CL)), Some(Always));
            assert_eq!(
                access(&f, Read, L::Register8(B::DL)),
                indirect.then_some(Always)
            );
            assert_eq!(access(&f, Write, L::Register8(B::DL)), None);
            assert_eq!(
                access(&f, Read, L::Register16(W::AX)),
                insert.then_some(Always)
            );
            assert_eq!(
                access(&f, Write, L::Register16(W::AX)),
                (!insert).then_some(Always)
            );

            // The possible start offsets are 0..15. A field ending exactly
            // at bit 15 advances the pointer without touching the next word.
            let bits = if indirect {
                1..=16
            } else {
                selector + 1..=selector + 1
            };
            let ends = bits
                .flat_map(|n| (0..16).map(move |bit| bit + n))
                .collect::<Vec<_>>();
            let carry = if ends.iter().all(|&n| n >= 16) {
                Always
            } else {
                Conditional
            };
            assert_eq!(access(&f, Write, L::Register16(index)), Some(carry));
            let crosses = ends.iter().any(|&n| n > 16);
            assert_eq!(access(&f, Read, first.clone()), Some(Always));
            assert_eq!(access(&f, Write, first.clone()), insert.then_some(Always));
            assert_eq!(
                access(&f, Read, next.clone()),
                crosses.then_some(Conditional)
            );
            assert_eq!(
                access(&f, Write, next.clone()),
                (insert && crosses).then_some(Conditional)
            );
        }
    }
}

#[test]
fn extract_honors_source_segment_overrides() {
    // EXT p. 82 explicitly permits each source segment.
    for (prefix, s, segment) in [
        (0x26, S::ES, Register(S::ES)),
        (0x2e, S::CS, Seg::CurrentCode(0x2200)),
        (0x36, S::SS, Register(S::SS)),
        (0x3e, S::DS, Register(S::DS)),
    ] {
        for b in [
            &[prefix, 0x0f, 0x33, 0xd1][..],
            &[prefix, 0x0f, 0x3b, 0xc1, 7],
        ] {
            let f = facts(b);
            assert_eq!(access(&f, Read, L::SegmentRegister(s)), Some(Always));
            assert_eq!(
                access(&f, Read, mem(segment, O::Register(W::SI), 2)),
                Some(Always)
            );
            assert!(
                f.location_accesses
                    .iter()
                    .all(|a| !matches!(a.location,L::Memory(m) if m.segment!=segment))
            );
        }
    }
}

// NEC Table 2-1 distinguishes a blank (preserved) from U (undefined).
// A new definition is needed for both modified and undefined results.
fn check_bit_flags(bytes: &[u8], replaces: bool) {
    let f = facts(bytes);
    for flag in [
        Flag::AuxiliaryCarry,
        Flag::Carry,
        Flag::Overflow,
        Flag::Parity,
        Flag::Sign,
        Flag::Zero,
    ] {
        assert_eq!(
            access(&f, Read, L::Flag(flag)),
            None,
            "{bytes:02X?} {flag:?}"
        );
        assert_eq!(
            access(&f, Write, L::Flag(flag)),
            replaces.then_some(Always),
            "{bytes:02X?} {flag:?}"
        );
    }
}

#[test]
fn bit_fields_leave_all_six_arithmetic_flags_undefined() {
    // INS and EXT, pp. 92 and 81. Both operand forms have six U cells.
    for op in [0x31, 0x33] {
        for offset in 0..8 {
            for length in 0..8 {
                check_bit_flags(&[0x0f, op, 0xc0 | length << 3 | offset], true);
            }
            for length in 0..16 {
                check_bit_flags(&[0x0f, op + 8, 0xc0 | offset, length], true);
            }
        }
    }
}

#[test]
fn only_test1_affects_flags_among_the_four_bit_operations() {
    // pp. 54, 110, 144, 163. TEST1 clears CY/V, updates Z and leaves
    // AC/P/S undefined. CLR1, SET1 and NOT1 all have blank flag rows.
    for op in 0x10..=0x1f {
        for rm in [0xc2, 0x04] {
            let b = [0x0f, op, rm, 2];
            let test = matches!(op, 0x10 | 0x11 | 0x18 | 0x19);
            check_bit_flags(&b[..if op < 0x18 { 3 } else { 4 }], test);
        }
    }
}

#[test]
fn single_rotates_affect_only_carry_and_overflow() {
    // pp. 134, 137, 139, 142. Only ROLC/RORC consume carry.
    for opcode in [0xd0, 0xd1] {
        for m in 0xc0..=0xdf {
            let f = facts(&[opcode, m]);
            assert_eq!(
                access(&f, Read, L::Flag(Flag::Carry)),
                (m >= 0xd0).then_some(Always)
            );
            for flag in [Flag::Carry, Flag::Overflow] {
                assert_eq!(access(&f, Write, L::Flag(flag)), Some(Always));
            }
            for flag in [Flag::Sign, Flag::Zero, Flag::Parity, Flag::AuxiliaryCarry] {
                assert_eq!(access(&f, Write, L::Flag(flag)), None);
            }
        }
    }
}

// NEC, PREPARE and DISPOSE (pp. 120–121, 74), POP R (p. 118).
// Table 2-8, p. 179 gives a separate transfer count including both reads
// and writes. Retain duplicate bytes so overlaps cannot hide missing data.
fn stack_bytes(f: &InstructionSemantics, kind: AccessKind) -> Vec<i16> {
    let mut offsets = Vec::new();
    for a in &f.location_accesses {
        if let L::Memory(m) = a.location
            && a.kind == kind
        {
            assert_eq!(a.occurrence, Always);
            assert_eq!(m.segment, Register(S::SS));
            let len = i16::from(m.byte_len);
            let start = match m.offset {
                O::Stack => 0,
                O::StackRelative(d) => d,
                _ => panic!("expected an incoming SP-relative location, got {m:?}"),
            };
            offsets.extend(start..start + len);
        }
    }
    offsets.sort_unstable();
    offsets
}

#[test]
fn prepare_saves_bp_then_one_word_per_level_without_storing_the_locals() {
    for raw in 0..=255 {
        let f = facts(&[0xc8, 0xf0, 0x7f, raw]);
        let mut expected = vec![-2, -1];
        for i in 1..=i16::from(raw) {
            expected.extend([-2 - 2 * i, -1 - 2 * i]);
        }
        expected.sort_unstable();
        assert_eq!(stack_bytes(&f, Write), expected, "level {raw}");
    }
}

#[test]
fn pop_r_skips_the_saved_sp_word_while_push_r_stores_all_eight() {
    assert_eq!(
        stack_bytes(&facts(&[0x60]), Write),
        (-16..0).collect::<Vec<_>>()
    );
    assert_eq!(
        stack_bytes(&facts(&[0x61]), Read),
        (0..6).chain(8..16).collect::<Vec<_>>()
    );
}

#[test]
fn dispose_reads_the_saved_word_from_ss_bp_before_assigning_the_new_bp() {
    let f = facts(&[0xc9]);
    assert_eq!(access(&f, Read, L::Register16(W::BP)), Some(Always));
    assert_eq!(access(&f, Read, L::Register16(W::SP)), None);
    let saved = mem(
        Register(S::SS),
        O::Effective {
            base: Base::Bp,
            displacement: 0,
        },
        2,
    );
    assert_eq!(access(&f, Read, saved), Some(Always));
    assert_eq!(
        f.location_accesses
            .iter()
            .filter(|a| matches!(a.location, L::Memory(_)))
            .count(),
        1
    );
    for r in [W::BP, W::SP] {
        assert_eq!(access(&f, Write, L::Register16(r)), Some(Always));
    }
}

#[test]
fn only_far_control_transfers_replace_ps_and_only_far_calls_save_it() {
    // NEC BR p. 41, CALL pp. 49–50, RET p. 129. PS is CS in this API.
    for (bytes, saves, replaces) in [
        (&[0xe8, 0, 0][..], false, false),
        (&[0xff, 0x10], false, false),
        (&[0x9a, 0, 1, 0, 2], true, true),
        (&[0xff, 0x18], true, true),
        (&[0xe9, 0, 0], false, false),
        (&[0xff, 0x20], false, false),
        (&[0xea, 0, 1, 0, 2], false, true),
        (&[0xff, 0x28], false, true),
        (&[0xc3], false, false),
        (&[0xc2, 8, 0], false, false),
        (&[0xcb], false, true),
        (&[0xca, 8, 0], false, true),
    ] {
        let f = facts(bytes);
        assert_eq!(
            access(&f, Read, L::SegmentRegister(S::CS)),
            saves.then_some(Always),
            "{bytes:02X?}"
        );
        assert_eq!(
            access(&f, Write, L::SegmentRegister(S::CS)),
            replaces.then_some(Always),
            "{bytes:02X?}"
        );
        if saves {
            assert_eq!(stack_bytes(&f, Write), [-4, -3, -2, -1]);
        }
        if bytes[0] == 0xff {
            // [BX+SI] contains an offset or a four-byte segment:offset pair.
            let m = mem(
                Register(S::DS),
                O::Effective {
                    base: Base::BxSi,
                    displacement: 0,
                },
                if replaces { 4 } else { 2 },
            );
            assert_eq!(access(&f, Read, m), Some(Always), "{bytes:02X?}");
        }
    }
}

#[test]
fn repeat_tests_the_current_comparison_result_after_the_count_guard() {
    // NEC, pp. 124 and 126–128. CW is tested before the comparison.
    // The repeat predicate uses the Z or CY produced by that comparison.
    for prefix in [0xf3, 0xf2, 0x65, 0x64] {
        for op in [0xa6, 0xa7, 0xae, 0xaf] {
            let f = facts(&[prefix, op]);
            assert_eq!(access(&f, Read, L::Register16(W::CX)), Some(Always));
            assert_eq!(access(&f, Write, L::Register16(W::CX)), Some(Conditional));
            assert_eq!(
                access(&f, Read, L::Flag(Flag::Direction)),
                Some(Conditional)
            );
            for flag in [Flag::Zero, Flag::Carry] {
                assert_eq!(
                    access(&f, Read, L::Flag(flag)),
                    None,
                    "{prefix:02x} {op:02x}"
                );
                assert_eq!(access(&f, Write, L::Flag(flag)), Some(Conditional));
            }
        }
    }
    // A LOOPZ tests the incoming Z flag directly.
    assert_eq!(
        access(&facts(&[0xe1, 0]), Read, L::Flag(Flag::Zero)),
        Some(Always)
    );
}

#[test]
fn unpacked_decimal_adjust_consumes_ac_and_produces_cy() {
    // NEC ADJBA and ADJBS, pp. 21–22. The AH adjustment is guarded.
    for op in [0x37, 0x3f] {
        let f = facts(&[op]);
        assert_eq!(access(&f, Read, L::Flag(Flag::Carry)), None);
        assert_eq!(
            access(&f, Read, L::Flag(Flag::AuxiliaryCarry)),
            Some(Always)
        );
        assert_eq!(access(&f, Write, L::Flag(Flag::Carry)), Some(Always));
        for k in [Read, Write] {
            assert_eq!(access(&f, k, L::Register16(W::AX)), None);
            assert_eq!(access(&f, k, L::Register8(B::AL)), Some(Always));
            assert_eq!(access(&f, k, L::Register8(B::AH)), Some(Conditional));
        }
    }
}

#[test]
fn undefined_auxiliary_carry_is_not_an_unchanged_flag() {
    // NEC Table 2-1 distinguishes U from a blank entry in the flag table.
    // AND, OR, XOR, TEST, CVTBD and CVTDB mark AC as U.
    for bytes in [
        [0x24, 1],
        [0x0c, 1],
        [0x34, 1],
        [0xa8, 1],
        [0xd4, 10],
        [0xd5, 10],
    ] {
        let f = facts(&bytes);
        assert_eq!(
            access(&f, Write, L::Flag(Flag::AuxiliaryCarry)),
            Some(Always),
            "{bytes:02x?}"
        );
    }
}
