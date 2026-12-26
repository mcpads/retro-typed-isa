use typed_isa_core::{StaticSemantics, TypedIsa};
use v30mz::{
    AnalysisPoint, CodeLocation, DecodeError, Instruction, InterruptState, Operand, Register16,
    V30Mz, VSeriesInstruction, decode_bytes, encode_bytes,
};

fn assert_semantics(instruction: &Instruction) {
    V30Mz::semantics(
        instruction,
        &AnalysisPoint::new(
            CodeLocation {
                seg: 0x1000,
                off: 0x0100,
            },
            InterruptState::Unknown,
        ),
    )
    .unwrap();
}

#[test]
fn prepare_preserves_all_level_bits_but_only_uses_the_low_five() {
    // NEC A13761EJ1V0UM00 p. 15 and 16-Bit V Series PREPARE pp. 120–121.
    use typed_isa_core::{AccessKind, AccessOccurrence};
    use v30mz::{EffectiveAddressBase, Location, OffsetAddress, SegmentRegister, SegmentSelection};

    let at = AnalysisPoint::new(
        CodeLocation {
            seg: 0x2000,
            off: 0x1000,
        },
        InterruptState::Unknown,
    );
    for raw in 0..=u8::MAX {
        let bytes = [0xc8, 0, 0, raw];
        let decoded = V30Mz::decode_one(&bytes, &at.location).unwrap();
        let facts = V30Mz::semantics(decoded.instruction(), &at).unwrap();
        assert_eq!(
            V30Mz::encode_one(decoded.instruction(), &at.location)
                .unwrap()
                .as_slice(),
            bytes
        );
        let mut actual = Vec::new();
        for access in &facts.location_accesses {
            if let (AccessKind::Read, Location::Memory(memory)) = (access.kind, &access.location) {
                assert_eq!(access.occurrence, AccessOccurrence::Always);
                assert_eq!(
                    memory.segment,
                    SegmentSelection::Register(SegmentRegister::SS)
                );
                let OffsetAddress::Effective {
                    base: EffectiveAddressBase::Bp,
                    displacement,
                } = memory.offset
                else {
                    panic!("unexpected PREPARE source {memory:?}");
                };
                actual.extend(displacement..displacement + i16::from(memory.byte_len));
            }
        }
        actual.sort_unstable();
        let level = i16::from(raw & 31);
        let expected: Vec<_> = (1..level)
            .rev()
            .flat_map(|i| [-2 * i, -2 * i + 1])
            .collect();
        assert_eq!(actual, expected, "V30MZ PREPARE {raw:#04x}");
    }
}

// NEC A13761EJ1V0UM00 Appendix A assigns every other primary byte to an
// instruction. These eight bytes are the entire undefined primary set for
// V30MZ; 0F, 64/65, and the 66/67 FPO2 forms are defined by V30HL but explicitly
// removed by section 3.6.1 remark 1.
const MANUAL_UNDEFINED_PRIMARY: [u8; 8] = [0x0f, 0x63, 0x64, 0x65, 0x66, 0x67, 0xd6, 0xf1];
const MANUAL_PREFIX_PRIMARY: [u8; 7] = [0x26, 0x2e, 0x36, 0x3e, 0xf0, 0xf2, 0xf3];

#[test]
fn port_operands_resolve_only_the_immediate_address() {
    use typed_isa_core::{AccessOccurrence, ReferenceKind, StaticReference};
    use v30mz::Reference;

    let at = AnalysisPoint::new(CodeLocation { seg: 0, off: 0 }, InterruptState::Unknown);
    for (opcode, byte_len, kind) in [
        (0xe4, 1, ReferenceKind::Read),
        (0xe7, 2, ReferenceKind::Write),
    ] {
        let direct = V30Mz::decode_one(&[opcode, 0x40], &at.location).unwrap();
        assert_eq!(
            V30Mz::semantics(direct.instruction(), &at)
                .unwrap()
                .static_references,
            [StaticReference {
                target: Reference::Port {
                    port: 0x40,
                    byte_len
                },
                kind,
                occurrence: AccessOccurrence::Always,
            }]
        );
    }
    for opcode in [0xec, 0xef] {
        let dynamic = V30Mz::decode_one(&[opcode], &at.location).unwrap();
        assert!(
            V30Mz::semantics(dynamic.instruction(), &at)
                .unwrap()
                .static_references
                .is_empty()
        );
    }
}

#[test]
fn every_primary_opcode_matches_the_manual_partition() {
    let mut instruction_count = 0;
    let mut prefix_count = 0;
    let mut undefined_count = 0;

    for opcode in u8::MIN..=u8::MAX {
        if MANUAL_UNDEFINED_PRIMARY.contains(&opcode) {
            undefined_count += 1;
            assert!(matches!(
                decode_bytes(&[opcode, 0, 0, 0, 0, 0]),
                Err(DecodeError::UndefinedPrimaryOpcode { opcode: rejected }) if rejected == opcode
            ));
        } else if MANUAL_PREFIX_PRIMARY.contains(&opcode) {
            prefix_count += 1;
            let bytes: &[u8] = match opcode {
                0xf0 => &[0xf0, 0x90],
                0xf2 => &[0xf2, 0xa6],
                0xf3 => &[0xf3, 0xa4],
                _ => &[opcode, 0xa4],
            };
            let decoded = decode_bytes(bytes).unwrap();
            assert_semantics(decoded.instruction());
        } else {
            instruction_count += 1;
            let mut bytes = [0_u8; 15];
            bytes[0] = opcode;
            let decoded = decode_bytes(&bytes).unwrap_or_else(|_| {
                panic!("manual instruction primary {opcode:#04x} did not decode")
            });
            assert_semantics(decoded.instruction());
        }
    }

    assert_eq!(
        (instruction_count, prefix_count, undefined_count),
        (241, 7, 8)
    );
}

#[test]
fn v30hl_only_extensions_cannot_enter_the_typed_profile() {
    for bytes in [
        &[0x0f, 0x10, 0xc0][..],
        &[0x0f, 0xff, 0x80][..],
        &[0x64, 0xa6][..],
        &[0x65, 0xa6][..],
    ] {
        assert!(matches!(
            decode_bytes(bytes),
            Err(DecodeError::UndefinedPrimaryOpcode { .. })
        ));
        let v30_instruction = v30::decode_bytes(bytes).unwrap().instruction;
        assert!(Instruction::new(v30_instruction).is_err());
    }
}

#[test]
fn standard_v30mz_forms_round_trip_through_the_profile() {
    let instruction = Instruction::new(VSeriesInstruction::Mov {
        dest: Operand::Reg16(Register16::AX),
        src: Operand::Reg16(Register16::BX),
    })
    .unwrap();
    assert_eq!(encode_bytes(&instruction).unwrap(), [0x89, 0xd8]);
    assert_eq!(
        decode_bytes(&[0x8b, 0xc3]).unwrap().instruction(),
        &instruction
    );
}

#[test]
fn profile_implements_the_shared_static_protocol() {
    assert_eq!(V30Mz::PROFILE_ID, "v30mz");
    let at = v30mz::CodeLocation { seg: 0, off: 0 };
    let decoded = V30Mz::decode_one(&[0x90], &at).unwrap();
    assert_eq!(decoded.source().as_slice(), [0x90]);
    assert_eq!(
        V30Mz::encode_one(decoded.instruction(), &at)
            .unwrap()
            .as_slice(),
        [0x90]
    );
}

#[test]
fn checked_assembler_keeps_relative_targets_inside_the_exact_profile() {
    let mut assembler = v30mz::Assembler::new();
    assembler.label("again");
    assembler
        .emit(Instruction::new(VSeriesInstruction::Nop).unwrap())
        .emit_jump_short("again");
    let program = assembler
        .assemble(CodeLocation {
            seg: 0x2000,
            off: 0x100,
        })
        .unwrap();
    assert_eq!(program.bytes(), [0x90, 0xeb, 0xfd]);
    assert_eq!(program.instruction_spans().len(), 2);
    assert_eq!(program.instruction_spans()[1].offset, 1);
    assert_eq!(program.instruction_spans()[1].location.off, 0x101);
    assert_eq!(
        program.instruction_spans()[1].bytes.as_slice(),
        [0xeb, 0xfd]
    );
}
