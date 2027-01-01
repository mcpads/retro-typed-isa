//! Toshiba TLCS-900/H CPU manual, pp. 42–45, 68, 73–76, 108–112,
//! 118, 158–166. Register roles follow the encodings in the manual.

use tlcs900h::{
    AnalysisPoint, CurrentBank, CurrentRegister, EffectiveAddress, GeneralRegister,
    InstructionSemantics, Location, MemoryAddress, MemoryLocation,
    OperandSize::{self, Byte, Long, Word},
    RegisterLocation, Tlcs900H,
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{Always, Conditional},
    LocationAccess, StaticSemantics, TypedIsa,
};

const AT: AnalysisPoint = AnalysisPoint::with_current_bank(0x2200, 2);
fn facts(bytes: &[u8]) -> InstructionSemantics {
    let d = Tlcs900H::decode_one(bytes, &AT.location).unwrap();
    assert_eq!(d.source().as_slice(), bytes);
    assert_eq!(
        Tlcs900H::encode_one(d.instruction(), &AT.location)
            .unwrap()
            .as_slice(),
        bytes
    );
    Tlcs900H::semantics(d.instruction(), &AT).unwrap()
}

fn reg(index: u8, size: OperandSize) -> Location {
    Location::Register(RegisterLocation::Current {
        bank: CurrentBank::Known(2),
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

fn has(f: &InstructionSemantics, kind: AccessKind, location: Location) -> bool {
    f.location_accesses.contains(&LocationAccess {
        kind,
        location,
        occurrence: Always,
    })
}

fn destinations(f: &InstructionSemantics) -> Vec<Location> {
    f.location_accesses
        .iter()
        .filter(|a| a.kind == Write && matches!(a.location, Location::Register(_)))
        .map(|a| {
            assert_eq!(a.occurrence, Always);
            a.location
        })
        .collect()
}

#[test]
fn two_register_alu_writes_the_register_in_the_second_byte() {
    // pp. 160, 162. R,r encodes r in the prefix, R in the operation byte.
    for (base, size) in [(0xc8, Byte), (0xd8, Word), (0xe8, Long)] {
        for r in 0..8 {
            for dst in 0..8 {
                for op in [0x80, 0x90, 0xa0, 0xb0, 0xc0, 0xd0, 0xe0, 0xf0] {
                    let bytes = [base + r, op + dst];
                    let f = facts(&bytes);
                    assert!(has(&f, Read, reg(r, size)) && has(&f, Read, reg(dst, size)));
                    assert_eq!(
                        has(&f, Read, Location::CarryFlag),
                        matches!(op, 0x90 | 0xb0)
                    );
                    assert_eq!(
                        destinations(&f),
                        if op == 0xf0 {
                            vec![]
                        } else {
                            vec![reg(dst, size)]
                        },
                        "{bytes:02X?}"
                    );
                    assert!(has(&f, Write, Location::Flags));
                }
            }
        }
        let f = facts(&[base - 1, 0xf4, 0x81]);
        assert!(has(&f, Read, extended(0xf4, size)));
        assert_eq!(destinations(&f), [reg(1, size)]);
    }
}

#[test]
fn multiply_reads_the_low_half_and_divide_reads_the_whole_result_pair() {
    // Tables on pp. 74, 109. Compact byte operations select WA/BC/DE/HL
    // by the odd codes. Word operations select XWA through XSP directly.
    for (prefix, source, result, codes) in [
        (0xc8, Byte, Word, &[1, 3, 5, 7][..]),
        (0xd8, Word, Long, &[0, 1, 2, 3, 4, 5, 6, 7][..]),
    ] {
        for (dst, &code) in codes.iter().enumerate() {
            let pair = reg(dst as u8, result);
            let low = reg(code, source);
            for (op, imm, division) in [
                (0x40, 8, false),
                (0x48, 9, false),
                (0x50, 10, true),
                (0x58, 11, true),
            ] {
                let check = |f: &InstructionSemantics| {
                    assert_eq!(destinations(f), [pair]);
                    assert_eq!(has(f, Read, pair), division);
                    assert!(has(f, Read, if division { pair } else { low }));
                    assert_eq!(has(f, Write, Location::ParityOverflowFlag), division);
                    assert!(!f.may_write::<Tlcs900H>(&Location::CarryFlag));
                };
                for r in 0..8 {
                    let f = facts(&[prefix + r, op + code]);
                    assert!(has(&f, Read, reg(r, source)));
                    check(&f);
                }
                let b = [prefix + code, imm, 5, 0];
                check(&facts(&b[..2 + source.byte_len()]));
                let f = facts(&[prefix - 8, 0x51, op + code]);
                assert!(has(
                    &f,
                    Read,
                    Location::Memory(MemoryLocation {
                        address: EffectiveAddress::Operand(MemoryAddress::Direct8(0x51)),
                        byte_len: source.byte_len() as u8,
                    })
                ));
                check(&f);
            }
        }
    }
    for (prefix, source, result) in [(0xc7, Byte, Word), (0xd7, Word, Long)] {
        for code in [0x00, 0x14, 0xd8, 0xec, 0xf0, 0xf4, 0xf8, 0xfc] {
            for imm in 8..=11 {
                let b = [prefix, code, imm, 5, 0];
                let f = facts(&b[..3 + source.byte_len()]);
                // CPU900H-45. AT has RFP=2, so the previous bank is 1.
                let physical = match code {
                    0xd8 => 0x18,
                    0xec => 0x2c,
                    _ => code,
                };
                assert_eq!(destinations(&f), [extended(physical, result)]);
                assert!(has(
                    &f,
                    Read,
                    extended(physical, if imm < 10 { source } else { result })
                ));
            }
        }
    }
}

#[test]
fn scc_reads_the_tested_flags_and_always_assigns_the_result() {
    // pp. 44, 164. F and T are constants.
    for (prefix, size) in [(0xc8, Byte), (0xd8, Word)] {
        for r in 0..8 {
            for cc in 0..16 {
                let f = facts(&[prefix + r, 0x70 + cc]);
                assert_eq!(
                    f.may_read::<Tlcs900H>(&Location::Flags),
                    !matches!(cc, 0 | 8)
                );
                assert_eq!(destinations(&f), [reg(r, size)]);
                assert!(!f.may_write::<Tlcs900H>(&Location::Flags));
            }
        }
    }
}

#[test]
fn decimal_adjust_consumes_flags_and_pointer_adjust_can_leave_the_register_untouched() {
    for r in 0..8 {
        // p. 68. C, H and N determine the adjustment.
        let f = facts(&[0xc8 + r, 0x10]);
        for input in [
            Location::CarryFlag,
            Location::HalfCarryFlag,
            Location::SubtractFlag,
        ] {
            assert!(has(&f, Read, input));
        }
        assert!(!f.may_write::<Tlcs900H>(&Location::SubtractFlag));
        for output in [
            Location::SignFlag,
            Location::ZeroFlag,
            Location::HalfCarryFlag,
            Location::ParityOverflowFlag,
            Location::CarryFlag,
        ] {
            assert!(has(&f, Write, output));
        }
        for (prefix, size) in [(0xd8, Word), (0xe8, Long)] {
            // p. 118. Only an odd value is incremented.
            let f = facts(&[prefix + r, 0x14]);
            let location = reg(r, size);
            assert!(has(&f, Read, location));
            assert!(f.location_accesses.contains(&LocationAccess {
                kind: Write,
                location,
                occurrence: Conditional
            }));
            assert!(!has(&f, Write, location));
        }
    }
}

#[test]
fn flag_preservation_depends_on_the_instruction_and_operand_width() {
    for r in 0..8 {
        let unchanged = |b: &[u8]| {
            assert!(
                !facts(b).may_write::<Tlcs900H>(&Location::Flags),
                "{b:02X?}"
            );
        };
        for op in [0x60, 0x68] {
            let changes_except_c = |f: &InstructionSemantics| {
                for bit in [
                    Location::SignFlag,
                    Location::ZeroFlag,
                    Location::HalfCarryFlag,
                    Location::ParityOverflowFlag,
                    Location::SubtractFlag,
                ] {
                    assert!(has(f, Write, bit));
                }
                assert!(!f.may_write::<Tlcs900H>(&Location::CarryFlag));
            };
            changes_except_c(&facts(&[0xc8 + r, op]));
            for prefix in [0xd8, 0xe8] {
                unchanged(&[prefix + r, op]);
            }
            // Unlike register INC/DEC, word-sized memory INC/DEC affect F.
            changes_except_c(&facts(&[0x90 + r, op]));
        }
        for prefix in [0xc8, 0xd8] {
            unchanged(&[prefix + r, 0x1c, 0x06]);
        }
        for prefix in [0xd8, 0xe8] {
            for op in [0x12, 0x13, 0x14] {
                unchanged(&[prefix + r, op]);
            }
        }
        unchanged(&[0xd8 + r, 0x16]);
        for op in [0x38, 0x3c] {
            for (offset, value) in [(0, 7), (1, 6), (2, 4)] {
                unchanged(&[0xd8 + r, op + offset, value, 0]);
            }
        }
    }
}
