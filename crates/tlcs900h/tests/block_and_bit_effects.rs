//! Toshiba TLCS-900/H CPU, instruction tables on pp. 159, 163 and 165.

use tlcs900h::{
    AnalysisPoint, CurrentBank, CurrentRegister, EffectiveAddress, ImplicitState,
    InstructionSemantics, Location, MemoryAddress, MemoryLocation,
    OperandSize::{self, Byte, Long, Word},
    RegisterLocation, Tlcs900H,
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{Always, Conditional},
    LocationAccess, StaticSemantics, TypedIsa,
};

const A: Location = Location::Implicit(ImplicitState::Accumulator);
fn facts(bytes: &[u8]) -> InstructionSemantics {
    let at = AnalysisPoint::new(0x6000);
    let d = Tlcs900H::decode_one(bytes, &at.location).unwrap();
    assert_eq!(d.source().as_slice(), bytes);
    Tlcs900H::semantics(d.instruction(), &at).unwrap()
}
fn reg(i: u8, size: OperandSize) -> Location {
    Location::Register(RegisterLocation::Current {
        bank: CurrentBank::Unknown,
        register: CurrentRegister::new(i).unwrap(),
        size,
    })
}
fn indirect(i: u8, size: OperandSize) -> Location {
    Location::Memory(MemoryLocation {
        address: EffectiveAddress::Operand(MemoryAddress::CurrentIndirect(
            CurrentRegister::new(i).unwrap(),
        )),
        byte_len: size.byte_len() as u8,
    })
}
fn has(f: &InstructionSemantics, k: AccessKind, l: Location) -> bool {
    f.location_accesses.contains(&LocationAccess {
        kind: k,
        location: l,
        occurrence: Always,
    })
}

#[test]
fn block_copies_update_both_pointers_and_bc() {
    for (prefix, size) in [(0x80, Byte), (0x90, Word)] {
        // XDE <- XHL or XIX <- XIY. The memory operands use the
        // incoming pointers even when those registers are updated.
        for (dst, src) in [(2, 3), (4, 5)] {
            for op in 0x10..=0x13 {
                let f = facts(&[prefix + src, op]);
                assert!(has(&f, Read, indirect(src, size)));
                assert!(has(&f, Write, indirect(dst, size)));
                for bit in [
                    Location::HalfCarryFlag,
                    Location::ParityOverflowFlag,
                    Location::SubtractFlag,
                ] {
                    assert!(has(&f, Write, bit));
                }
                for bit in [Location::SignFlag, Location::ZeroFlag, Location::CarryFlag] {
                    assert!(!f.may_write::<Tlcs900H>(&bit));
                }
                for l in [reg(dst, Long), reg(src, Long), reg(1, Word)] {
                    assert!(has(&f, Read, l) && has(&f, Write, l), "{l:?}");
                }
            }
        }
    }
}

#[test]
fn block_comparisons_use_one_pointer_and_compare_with_a_or_wa() {
    for (prefix, size, acc) in [(0x80, Byte, A), (0x90, Word, reg(0, Word))] {
        for r in 0..8 {
            for op in 0x14..=0x17 {
                let f = facts(&[prefix + r, op]);
                assert!(has(&f, Read, indirect(r, size)));
                assert!(has(&f, Read, acc));
                for bit in [
                    Location::SignFlag,
                    Location::ZeroFlag,
                    Location::HalfCarryFlag,
                    Location::ParityOverflowFlag,
                    Location::SubtractFlag,
                ] {
                    assert!(has(&f, Write, bit));
                }
                assert!(!f.may_write::<Tlcs900H>(&Location::CarryFlag));
                for l in [reg(r, Long), reg(1, Word)] {
                    assert!(has(&f, Read, l) && has(&f, Write, l), "{l:?}");
                }
                assert!(!f.location_accesses.iter().any(|a| matches!(
                    a.location,
                    Location::Implicit(ImplicitState::StringDestination)
                ) || (a.kind == Write
                    && matches!(a.location, Location::Memory(_)))));
            }
        }
    }
}

#[test]
fn bit_search_writes_a_and_only_test_and_set_both_writes_and_tests_the_bit() {
    for r in 0..8 {
        for op in [0x0e, 0x0f] {
            let f = facts(&[0xd8 + r, op]);
            assert!(has(&f, Read, reg(r, Word)) && has(&f, Write, A));
            assert!(!has(&f, Write, reg(r, Word)));
            assert!(has(&f, Write, Location::ParityOverflowFlag));
            assert!(!f.may_write::<Tlcs900H>(&Location::ZeroFlag));
        }
    }
    // TSET, SET, BIT. Select register C or HL and memory at XDE.
    for (r_op, m_op, writes, tests) in [
        (0x34, 0xa8, true, true),
        (0x31, 0xb8, true, false),
        (0x33, 0xc8, false, true),
    ] {
        for bit in 0..8 {
            for (f, operand) in [
                (facts(&[0xcb, r_op, bit]), reg(3, Byte)),
                (facts(&[0xdb, r_op, bit]), reg(3, Word)),
                (facts(&[0xb2, m_op + bit]), indirect(2, Byte)),
            ] {
                assert!(has(&f, Read, operand));
                assert_eq!(has(&f, Write, operand), writes);
                assert_eq!(has(&f, Write, Location::ZeroFlag), tests);
                assert!(!f.may_write::<Tlcs900H>(&Location::CarryFlag));
            }
        }
    }
}

#[test]
fn variable_bit_numbers_and_shift_counts_read_a() {
    // The other operands do not name the accumulator.
    for op in 0..5 {
        for b in [[0xcb, 0x28 + op], [0xb2, 0x28 + op]] {
            let f = facts(&b);
            assert!(has(&f, Read, A), "{b:02X?}");
            assert_eq!(has(&f, Read, Location::CarryFlag), op < 3);
            assert_eq!(
                f.location_accesses.contains(&LocationAccess {
                    kind: Read,
                    location: Location::CarryFlag,
                    occurrence: Conditional,
                }),
                op == 4
            );
            assert_eq!(has(&f, Write, Location::CarryFlag), op != 4);
        }
    }
    for prefix in [0xcb, 0xdb, 0xeb] {
        for op in 0..8 {
            for (f, variable) in [
                (facts(&[prefix, 0xf8 + op]), true),
                (facts(&[prefix, 0xe8 + op, 1]), false),
            ] {
                assert_eq!(has(&f, Read, A), variable);
                assert_eq!(has(&f, Read, Location::CarryFlag), matches!(op, 2 | 3));
            }
        }
    }
}
