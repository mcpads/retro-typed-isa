//! Independent HuC6280 coverage derived from the processor software manual.
//!
//! Normative source: Hudson Soft, *HuC6280 CMOS 8-bit Microprocessor Software
//! Manual*, Tables 2-1-1, 2-2-1 through 2-2-3, and the instruction encoding
//! tables on pages S8-17 through S8-108. A preserved scan is available at:
//! https://github.com/MiSTer-devel/TurboGrafx16_MiSTer/blob/master/docs/HuC6280%20-%20CMOS%208-bit%20Microprocessor%20Software%20Manual.pdf
//!
//! The manual defines 234 selector slots and leaves 22 slots undefined. Those
//! undefined slots are expected to fail closed.
//!
//! This fixture is not generated from the production selector table, form
//! catalog, documentation predicate, or decoder.

use huc6280::{
    AddressPattern, AddressingMode, AnalysisPoint, DecodeError, HardwarePort, HuC6280,
    IndexRegister, Instruction, Location, MemoryAddress, MemoryLocation, Mnemonic, Operand,
    Reference, RegisterLocation, StatusLocation, TState, decode_bytes, encode_bytes,
};
use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, InlineEncode, ReferenceKind, StaticSemantics,
    TypedIsa, UnplacedEncode,
};

#[path = "fixtures/opcodes.rs"]
mod opcodes;
use opcodes::*;

#[test]
fn every_manual_selector_has_the_documented_form_and_exact_lowering() {
    for (opcode, entry) in (0u8..=255).zip(MANUAL) {
        let source = [opcode, 0x92, 0xB4, 0x56, 0x78, 0x9A, 0xBC];

        let Some((spelling, expected_form)) = entry else {
            assert_eq!(
                decode_bytes(&source),
                Err(DecodeError::UndocumentedOpcode { opcode }),
                "manual-undefined selector ${opcode:02X} must fail closed"
            );
            continue;
        };

        let decoded = decode_bytes(&source)
            .unwrap_or_else(|error| panic!("manual opcode ${opcode:02X}: {error}"));
        assert_eq!(decoded.form(), expected_form, "manual opcode {opcode:02X}");
        assert_eq!(decoded.mnemonic().to_string(), spelling);
        assert!(decoded.opcode_is_documented());

        let (operand, expected_len) = manual_operand(expected_form.mode);
        let expected = Instruction::from_opcode(opcode, operand).unwrap();
        assert_eq!(decoded, expected, "operand of ${opcode:02X}");
        assert_eq!(
            Instruction::new(expected_form.mnemonic, expected_form.mode, operand),
            Ok(expected),
            "documented selector ${opcode:02X}"
        );
        assert_eq!(decoded.encoded_len(), expected_len);
        assert_eq!(
            encode_bytes(&expected).unwrap(),
            source[..expected_len],
            "manual opcode ${opcode:02X} did not lower exactly"
        );
        let prefix = &source[..expected_len];
        assert_eq!(
            HuC6280::encode_one(&expected, &0x8000).unwrap().as_slice(),
            prefix
        );
        HuC6280::with_encoded(&expected, &0x8000, |b| assert_eq!(b, prefix)).unwrap();
        HuC6280::with_unplaced(&expected, |b| assert_eq!(b, prefix)).unwrap();
        HuC6280::with_decoded(&source, &0x8000, |op, bytes| {
            assert_eq!(op, expected);
            assert_eq!(bytes, prefix);
        })
        .unwrap();
        for t_state in [TState::Clear, TState::Set, TState::Unknown] {
            let at = AnalysisPoint::new(0x8000, t_state);
            if opcode == 0x43 {
                // The common raw fixture uses 0x92. Check its preservation
                // above and use MPR7 for the manual's single-read rule.
                assert_eq!(
                    HuC6280::semantics(&decoded, &at),
                    Err(huc6280::SemanticError::UnspecifiedMappingRead { mask: 0x92 })
                );
                let tma = decode_bytes(&[0x43, 0x80]).unwrap();
                HuC6280::semantics(&tma, &at).unwrap();
                continue;
            }
            HuC6280::semantics(&decoded, &at)
                .unwrap_or_else(|error| panic!("manual opcode ${opcode:02X}: {error}"));
        }
    }
}

#[test]
fn manual_t_flag_rule_selects_accumulator_or_zero_page_x_and_then_clears() {
    let adc = decode_bytes(&[0x69, 0x11]).unwrap();
    let clear = HuC6280::semantics(&adc, &AnalysisPoint::new(0x4000, TState::Clear)).unwrap();
    assert!(clear.location_accesses.iter().any(|access| {
        access.location == Location::Register(RegisterLocation::Accumulator)
            && access.kind == AccessKind::Write
            && access.occurrence == AccessOccurrence::Always
    }));
    assert!(!clear.location_accesses.iter().any(|access| {
        matches!(
            access.location,
            Location::Memory(MemoryLocation {
                address: MemoryAddress::ZeroPage {
                    base: 0,
                    index: Some(IndexRegister::X),
                },
                ..
            })
        )
    }));

    let set = HuC6280::semantics(&adc, &AnalysisPoint::new(0x4000, TState::Set)).unwrap();
    assert!(!set.location_accesses.iter().any(|access| {
        access.location == Location::Register(RegisterLocation::Accumulator)
            && access.kind == AccessKind::Write
    }));
    assert!(set.location_accesses.iter().any(|access| {
        matches!(
            access.location,
            Location::Memory(MemoryLocation {
                address: MemoryAddress::ZeroPage {
                    base: 0,
                    index: Some(IndexRegister::X),
                },
                ..
            })
        ) && access.kind == AccessKind::Write
    }));
    assert_eq!(
        set.control_flow.fallthrough,
        Some(AnalysisPoint::new(0x4002, TState::Clear))
    );

    let unknown = HuC6280::semantics(&adc, &AnalysisPoint::new(0x4000, TState::Unknown)).unwrap();
    assert!(unknown.location_accesses.iter().any(|access| {
        access.location == Location::Register(RegisterLocation::Accumulator)
            && access.kind == AccessKind::Write
            && access.occurrence == AccessOccurrence::Conditional
    }));
    assert!(unknown.location_accesses.iter().any(|access| {
        access.location == Location::Register(RegisterLocation::X)
            && access.kind == AccessKind::Read
            && access.occurrence == AccessOccurrence::Conditional
    }));
}

#[test]
fn manual_special_forms_expose_mprs_ports_and_block_streams() {
    let tam = decode_bytes(&[0x53, 0x81]).unwrap();
    let tam = HuC6280::semantics(&tam, &AnalysisPoint::new(0, TState::Clear)).unwrap();
    for index in [0, 7] {
        assert!(tam.location_accesses.iter().any(|access| {
            access.location == Location::MemoryPageRegister(index)
                && access.kind == AccessKind::Write
        }));
    }

    let st2 = decode_bytes(&[0x23, 0x55]).unwrap();
    let st2 = HuC6280::semantics(&st2, &AnalysisPoint::new(0, TState::Clear)).unwrap();
    assert!(st2.location_accesses.iter().any(|access| {
        access.location == Location::HardwarePort(HardwarePort::Selector2)
            && access.kind == AccessKind::Write
    }));
    assert!(st2.static_references.iter().any(|reference| {
        reference.target == Reference::HardwarePort(HardwarePort::Selector2)
            && reference.kind == ReferenceKind::Write
    }));

    let tia = decode_bytes(&[0xe3, 0x00, 0x20, 0x00, 0x40, 0x00, 0x00]).unwrap();
    assert_eq!(tia.mnemonic(), Mnemonic::Tia);
    let tia = HuC6280::semantics(&tia, &AnalysisPoint::new(0, TState::Clear)).unwrap();
    assert!(tia.static_references.iter().any(|reference| {
        reference.target
            == Reference::Memory {
                address: 0x2000,
                byte_len: 65_536,
                pattern: AddressPattern::Increment,
            }
            && reference.kind == ReferenceKind::Read
    }));
    assert!(tia.static_references.iter().any(|reference| {
        reference.target
            == Reference::Memory {
                address: 0x4000,
                byte_len: 65_536,
                pattern: AddressPattern::Alternating,
            }
            && reference.kind == ReferenceKind::Write
    }));
}

#[test]
fn manual_control_and_status_families_have_shared_meaning() {
    let set = decode_bytes(&[0xf4]).unwrap();
    let set = HuC6280::semantics(&set, &AnalysisPoint::new(0xffff, TState::Clear)).unwrap();
    assert_eq!(
        set.control_flow.fallthrough,
        Some(AnalysisPoint::new(0, TState::Set))
    );
    assert!(set.location_accesses.iter().any(|access| {
        access.location == Location::Status(StatusLocation::MemoryOperation)
            && access.kind == AccessKind::Write
    }));

    let brk = decode_bytes(&[0x00]).unwrap();
    let brk = HuC6280::semantics(&brk, &AnalysisPoint::new(0x8000, TState::Set)).unwrap();
    assert!(matches!(
        brk.control_flow.action,
        ControlAction::Boundary(_)
    ));
    assert!(brk.static_references.iter().any(|reference| {
        reference.target
            == Reference::Memory {
                address: 0xfff6,
                byte_len: 2,
                pattern: AddressPattern::Increment,
            }
            && reference.kind == ReferenceKind::Read
    }));
}

fn manual_operand(mode: AddressingMode) -> (Operand, usize) {
    use AddressingMode::*;
    match mode {
        Implied | Accumulator => (Operand::None, 1),
        Immediate
        | ZeroPage
        | ZeroPageX
        | ZeroPageY
        | ZeroPageIndexedIndirectX
        | ZeroPageIndirectIndexedY
        | ZeroPageIndirect => (Operand::Byte(0x92), 2),
        Relative => (Operand::Relative(-110), 2),
        Absolute | AbsoluteX | AbsoluteY | AbsoluteIndirect | AbsoluteIndexedIndirectX => {
            (Operand::Word(0xB492), 3)
        }
        ZeroPageRelative => (
            Operand::ZeroPageRelative {
                address: 0x92,
                displacement: -76,
            },
            3,
        ),
        ImmediateZeroPage | ImmediateZeroPageX => (
            Operand::ImmediateZeroPage {
                immediate: 0x92,
                address: 0xB4,
            },
            3,
        ),
        ImmediateAbsolute | ImmediateAbsoluteX => (
            Operand::ImmediateAbsolute {
                immediate: 0x92,
                address: 0x56B4,
            },
            4,
        ),
        BlockTransfer => (
            Operand::BlockTransfer {
                source: 0xB492,
                destination: 0x7856,
                length: 0xBC9A,
            },
            7,
        ),
    }
}
