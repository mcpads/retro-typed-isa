//! Toshiba TLCS-900/H CPU manual, register layout and bank switching,
//! pp. 5–10, compact and extended register codes on pp. 42 and 45.

use tlcs900h::{
    AnalysisPoint,
    CurrentBank::{self, Known, Unknown},
    CurrentRegister, DecodeError, GeneralRegister, ImplicitState, Instruction,
    InstructionSemantics, Location, MainInstruction,
    OperandSize::{self, Byte, Long, Word},
    RegisterLocation, Tlcs900H, decode_bytes, encode_bytes,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
    LocationAccess, StaticSemantics,
    StorageRelation::{self, Disjoint, Overlapping, Same},
};

const RFP: Location = Location::Implicit(ImplicitState::RegisterFilePointer);

fn facts(bytes: &[u8], bank: CurrentBank) -> InstructionSemantics {
    let at = AnalysisPoint {
        location: 0x1000,
        current_bank: bank,
    };
    let decoded = decode_bytes(bytes).unwrap();
    Tlcs900H::semantics(decoded.instruction(), &at).unwrap()
}

#[test]
fn ldf_has_only_four_operands_in_the_900h_register_mode() {
    // pp. 7, 10, 95. The three-bit field is shared with other processors.
    for n in 0..=u8::MAX {
        let bytes = [0x17, n];
        let instruction = Instruction::Main(MainInstruction::LoadRegisterFilePointer(n));
        if n <= 3 {
            assert_eq!(decode_bytes(&bytes).unwrap().instruction(), &instruction);
            assert_eq!(encode_bytes(&instruction).unwrap(), bytes);
        } else {
            assert!(
                matches!(decode_bytes(&bytes), Err(DecodeError::ReservedField { .. })),
                "{n}"
            );
            assert!(encode_bytes(&instruction).is_err(), "{n}");
            assert!(
                Tlcs900H::semantics(&instruction, &AnalysisPoint::new(0)).is_err(),
                "{n}"
            );
        }
    }
}

#[test]
fn ldf_selects_a_known_bank_without_reading_the_old_bank() {
    for n in 0..=3 {
        let loaded = facts(&[0x17, n], Unknown);
        assert_eq!(
            loaded.control_flow.fallthrough,
            Some(AnalysisPoint {
                location: 0x1002,
                current_bank: Known(n)
            })
        );
        assert_eq!(
            loaded.location_accesses,
            [LocationAccess {
                location: RFP,
                kind: Write,
                occurrence: Always,
            }]
        );
    }
}

#[test]
fn incf_and_decf_rotate_the_bank_and_depend_on_its_old_value() {
    // pp. 10, 71, 84. Explicitly include both carry and borrow examples.
    for (before, inc, dec) in [
        (Known(0), Known(1), Known(3)),
        (Known(1), Known(2), Known(0)),
        (Known(2), Known(3), Known(1)),
        (Known(3), Known(0), Known(2)),
        (Unknown, Unknown, Unknown),
    ] {
        for (op, after) in [(0x0c, inc), (0x0d, dec)] {
            let result = facts(&[op], before);
            assert_eq!(
                result.control_flow.fallthrough,
                Some(AnalysisPoint {
                    location: 0x1001,
                    current_bank: after,
                })
            );
            assert_eq!(result.location_accesses.len(), 2);
            for kind in [Read, Write] {
                assert!(result.location_accesses.contains(&LocationAccess {
                    location: RFP,
                    kind,
                    occurrence: Always,
                }));
            }
        }
    }
}

#[test]
fn the_high_bit_of_rfp_is_fixed_at_zero() {
    // pp. 7–8. The high bit of the three-bit RFP field is fixed at zero.
    for (encoded, bank) in [(4, 0), (5, 1), (6, 2), (7, 3)] {
        assert_eq!(
            AnalysisPoint::with_current_bank(0, encoded).current_bank,
            Known(bank)
        );
    }
}

#[test]
fn only_restoring_the_whole_status_discards_the_incoming_bank() {
    for bank in 0..=3 {
        for (opcode, after) in [(0x03, Unknown), (0x19, Known(bank)), (0x02, Known(bank))] {
            let next = facts(&[opcode], Known(bank))
                .control_flow
                .fallthrough
                .unwrap();
            assert_eq!(next.current_bank, after);
        }
    }
}

fn compact(bank: CurrentBank, index: u8, size: OperandSize) -> Location {
    Location::Register(RegisterLocation::Current {
        bank,
        register: CurrentRegister::new(index).unwrap(),
        size,
    })
}

fn extended(code: u8, size: OperandSize) -> Location {
    Location::Register(RegisterLocation::Extended {
        register: GeneralRegister::new(code).unwrap(),
        size,
    })
}

fn check(left: Location, right: Location, relation: StorageRelation) {
    for (a, b) in [(left, right), (right, left)] {
        assert_eq!(
            Tlcs900H::storage_relation(&a, &b),
            relation,
            "{a:?} vs {b:?}"
        );
    }
}

#[test]
fn stack_operands_share_storage_with_explicit_register_views() {
    let a = Location::Implicit(ImplicitState::Accumulator);
    let xsp = Location::Implicit(ImplicitState::StackPointer);
    let mask = Location::Implicit(ImplicitState::InterruptMask);
    check(a, compact(Unknown, 1, Byte), Same);
    check(a, compact(Unknown, 0, Byte), Disjoint); // W
    check(a, compact(Unknown, 0, Word), Overlapping);
    check(a, extended(0xe0, Long), Overlapping);
    check(a, extended(0x20, Byte), StorageRelation::Unknown);
    check(xsp, compact(Known(3), 7, Long), Same);
    check(xsp, extended(0xfc, Long), Same);
    check(xsp, compact(Unknown, 7, Word), Overlapping);
    check(xsp, extended(0xff, Byte), Overlapping);
    check(xsp, compact(Unknown, 7, Byte), Disjoint); // L
    for field in [RFP, mask] {
        check(Location::Status, field, Overlapping);
        check(Location::Flags, field, Disjoint);
    }
    check(RFP, mask, Disjoint);
}

#[test]
fn the_register_map_distinguishes_bank_relative_absolute_and_fixed_storage() {
    // pp. 42, 45. The first byte selector is W, the second is A.
    for (index, code) in [0x21, 0x20, 0x25, 0x24, 0x29, 0x28, 0x2d, 0x2c]
        .into_iter()
        .enumerate()
    {
        check(
            compact(Known(2), index as u8, Byte),
            extended(code, Byte),
            Same,
        );
    }
    for (index, code) in [0x20, 0x24, 0x28, 0x2c, 0xf0, 0xf4, 0xf8, 0xfc]
        .into_iter()
        .enumerate()
    {
        for size in [Word, Long] {
            check(
                compact(Known(2), index as u8, size),
                extended(code, size),
                Same,
            );
        }
    }
    check(
        compact(Known(0), 0, Word),
        compact(Known(0), 1, Byte),
        Overlapping,
    );
    check(
        compact(Known(0), 0, Long),
        compact(Known(1), 0, Long),
        Disjoint,
    );
    check(compact(Known(0), 5, Long), compact(Known(1), 5, Long), Same);
    check(compact(Unknown, 2, Long), extended(0xe8, Long), Same);
    check(extended(0xd8, Long), extended(0xe8, Long), Disjoint);
    for relative in [0xd8, 0xe8] {
        check(
            extended(relative, Long),
            extended(0x18, Word),
            StorageRelation::Unknown,
        );
        check(extended(relative, Long), extended(0x14, Word), Disjoint);
    }
}
