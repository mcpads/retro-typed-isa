use i386::{
    AddressSize, AnalysisPoint, Boundary, CodeLocation, CodeMode, GeneralRegister, I386Code16,
    I386Code32, ImplicitState, InterruptState, Location, MemoryExtent, MemoryWidth, OffsetAddress,
    PortLocation, Reference, Register8, Register16, Register32, SegmentRegister, SemanticError,
    decode_bytes,
};
use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, ControlBoundary, ControlTarget, ReferenceKind,
    StaticReference, StaticSemantics, StorageRelation,
};

fn point(offset: u32, stack_address_size: AddressSize) -> AnalysisPoint {
    AnalysisPoint::new(
        CodeLocation::new(8, offset),
        InterruptState::Enabled,
        stack_address_size,
    )
}

fn has_access(
    semantics: &i386::InstructionSemantics,
    location: Location,
    kind: AccessKind,
    occurrence: AccessOccurrence,
) -> bool {
    semantics.location_accesses.iter().any(|access| {
        access.location == location && access.kind == kind && access.occurrence == occurrence
    })
}

#[test]
fn near_conditions_resolve_a_segmented_target_and_keep_fallthrough() {
    let instruction = decode_bytes(&[0x75, 0x02], CodeMode::Code16)
        .unwrap()
        .into_instruction();
    let semantics =
        I386Code16::semantics(&instruction, &point(0x1000, AddressSize::Bits16)).unwrap();

    assert_eq!(
        semantics.control_flow.fallthrough.unwrap().location,
        CodeLocation::new(8, 0x1002)
    );
    assert_eq!(
        semantics.control_flow.action,
        ControlAction::Transfer {
            target: ControlTarget::Direct(point(0x1004, AddressSize::Bits16)),
        }
    );
    assert!(semantics.static_references.is_empty());
}

#[test]
fn code16_successors_and_short_targets_wrap_at_sixteen_bits() {
    let nop = decode_bytes(&[0x90], CodeMode::Code16)
        .unwrap()
        .into_instruction();
    let nop = I386Code16::semantics(&nop, &point(0xffff, AddressSize::Bits16)).unwrap();
    assert_eq!(
        nop.control_flow.fallthrough.unwrap().location,
        CodeLocation::new(8, 0)
    );

    let jump = decode_bytes(&[0xeb, 1], CodeMode::Code16)
        .unwrap()
        .into_instruction();
    // Only the successor can wrap. The displacement byte must itself fit.
    assert!(matches!(
        I386Code16::semantics(&jump, &point(0xffff, AddressSize::Bits16)),
        Err(SemanticError::Encode(
            i386::EncodeError::LocationOverflow { .. }
        ))
    ));
    let jump = I386Code16::semantics(&jump, &point(0xfffe, AddressSize::Bits16)).unwrap();
    assert_eq!(
        jump.control_flow.action,
        ControlAction::Transfer {
            target: ControlTarget::Direct(point(1, AddressSize::Bits16)),
        }
    );
}

#[test]
fn immediate_ports_keep_the_direction_and_effective_transfer_size() {
    // Intel 80386 Programmer's Reference Manual §§8.1.1, 8.2.1 and IN/OUT.
    let at = point(0x1000, AddressSize::Bits16);
    for (bytes, code_mode, byte_len, kind) in [
        (&[0xe4, 0x40][..], CodeMode::Code16, 1, ReferenceKind::Read),
        (&[0xe7, 0x40], CodeMode::Code16, 2, ReferenceKind::Write),
        (
            &[0x66, 0xe5, 0x40],
            CodeMode::Code16,
            4,
            ReferenceKind::Read,
        ),
        (&[0xe7, 0x40], CodeMode::Code32, 4, ReferenceKind::Write),
        (
            &[0x66, 0xe5, 0x40],
            CodeMode::Code32,
            2,
            ReferenceKind::Read,
        ),
    ] {
        let instruction = decode_bytes(bytes, code_mode).unwrap().into_instruction();
        let facts = match code_mode {
            CodeMode::Code16 => I386Code16::semantics(&instruction, &at),
            CodeMode::Code32 => I386Code32::semantics(&instruction, &at),
        }
        .unwrap();
        assert_eq!(
            facts.static_references,
            [StaticReference {
                target: Reference::Port {
                    port: 0x40,
                    byte_len
                },
                kind,
                occurrence: AccessOccurrence::Always,
            }]
        );
        assert!(has_access(
            &facts,
            Location::Port {
                port: PortLocation::Immediate(0x40),
                byte_len
            },
            if kind == ReferenceKind::Read {
                AccessKind::Read
            } else {
                AccessKind::Write
            },
            AccessOccurrence::Always,
        ));
    }
}

#[test]
fn port_aliasing_uses_byte_ranges_and_keeps_dx_unresolved() {
    let port = |n, byte_len| Location::Port {
        port: PortLocation::Immediate(n),
        byte_len,
    };
    for (left, right, expected) in [
        (port(0x40, 1), port(0x40, 1), StorageRelation::Same),
        (port(0x40, 1), port(0x40, 2), StorageRelation::Overlapping),
        (port(0x40, 4), port(0x43, 1), StorageRelation::Overlapping),
        (port(0x40, 4), port(0x44, 1), StorageRelation::Disjoint),
        (port(0xff, 2), port(0, 1), StorageRelation::Disjoint),
    ] {
        assert_eq!(I386Code16::storage_relation(&left, &right), expected);
        assert_eq!(I386Code32::storage_relation(&right, &left), expected);
    }
    let at = point(0x1000, AddressSize::Bits16);
    for opcode in [0xec, 0xef, 0x6c, 0x6f] {
        // IN, OUT, INS, OUTS
        let instruction = decode_bytes(&[opcode], CodeMode::Code16)
            .unwrap()
            .into_instruction();
        let facts = I386Code16::semantics(&instruction, &at).unwrap();
        assert!(facts.static_references.is_empty());
        assert_eq!(
            facts.may_read::<I386Code16>(&port(0x40, 1)),
            matches!(opcode, 0xec | 0x6c)
        );
        assert_eq!(
            facts.may_write::<I386Code16>(&port(0x40, 1)),
            matches!(opcode, 0xef | 0x6f)
        );
        let dx = facts
            .location_accesses
            .iter()
            .find(|a| matches!(a.location, Location::Port { .. }))
            .unwrap()
            .location;
        assert_eq!(
            I386Code16::storage_relation(&dx, &port(0x40, 1)),
            StorageRelation::Unknown
        );
        assert_eq!(
            I386Code16::storage_relation(&port(0x40, 1), &dx),
            StorageRelation::Unknown
        );
    }
}

#[test]
fn stack_address_size_is_independent_of_the_code_profile() {
    let instruction = decode_bytes(&[0x50], CodeMode::Code16)
        .unwrap()
        .into_instruction();
    let semantics = I386Code16::semantics(&instruction, &point(0, AddressSize::Bits32)).unwrap();

    assert!(has_access(
        &semantics,
        Location::GeneralRegister(GeneralRegister::Doubleword(Register32::Esp)),
        AccessKind::Write,
        AccessOccurrence::Always,
    ));
    assert!(!has_access(
        &semantics,
        Location::GeneralRegister(GeneralRegister::Word(Register16::Sp)),
        AccessKind::Write,
        AccessOccurrence::Always,
    ));
}

#[test]
fn subregister_storage_relations_follow_the_80386_register_file() {
    let al = Location::GeneralRegister(GeneralRegister::Byte(Register8::Al));
    let ah = Location::GeneralRegister(GeneralRegister::Byte(Register8::Ah));
    let ax = Location::GeneralRegister(GeneralRegister::Word(Register16::Ax));
    let eax = Location::GeneralRegister(GeneralRegister::Doubleword(Register32::Eax));
    let ecx = Location::GeneralRegister(GeneralRegister::Doubleword(Register32::Ecx));

    assert_eq!(
        I386Code32::storage_relation(&al, &ah),
        StorageRelation::Disjoint
    );
    assert_eq!(
        I386Code32::storage_relation(&al, &ax),
        StorageRelation::Overlapping
    );
    assert_eq!(
        I386Code32::storage_relation(&ah, &eax),
        StorageRelation::Overlapping
    );
    assert_eq!(
        I386Code32::storage_relation(&eax, &ecx),
        StorageRelation::Disjoint
    );
}

#[test]
fn divide_fault_restarts_the_instruction_but_software_interrupt_resumes_after_it() {
    let divide = decode_bytes(&[0xf7, 0xf0], CodeMode::Code16)
        .unwrap()
        .into_instruction();
    let divide = I386Code16::semantics(&divide, &point(0x2000, AddressSize::Bits16)).unwrap();
    assert_eq!(
        divide.control_flow.action,
        ControlAction::Boundary(ControlBoundary::Trap {
            kind: Boundary::DivideError,
            target: Some(typed_isa_core::ControlTarget::Indirect(
                i386::IndirectTarget::InterruptVector(0),
            )),
            resume: Some(point(0x2000, AddressSize::Bits16)),
        })
    );

    let interrupt = decode_bytes(&[0xcd, 0x21], CodeMode::Code16)
        .unwrap()
        .into_instruction();
    let interrupt = I386Code16::semantics(&interrupt, &point(0x2000, AddressSize::Bits16)).unwrap();
    assert!(matches!(
        interrupt.control_flow.action,
        ControlAction::Boundary(ControlBoundary::Trap {
            kind: Boundary::Interrupt(0x21),
            resume: Some(AnalysisPoint {
                location,
                ..
            }),
            ..
        }) if location == CodeLocation::new(8, 0x2002)
    ));
    assert!(interrupt.location_accesses.iter().any(|access| {
        matches!(
            access.location,
            Location::Memory(i386::MemoryLocation {
                extent: MemoryExtent::KnownBytes(6),
                ..
            })
        ) && access.kind == AccessKind::Write
    }));
}

#[test]
fn direct_segment_offset_is_a_typed_memory_reference() {
    let instruction = decode_bytes(&[0xa1, 0x34, 0x12], CodeMode::Code16)
        .unwrap()
        .into_instruction();
    let semantics = I386Code16::semantics(&instruction, &point(0, AddressSize::Bits16)).unwrap();

    assert!(semantics.static_references.iter().any(|reference| {
        reference.target
            == Reference::Memory {
                segment: i386::SegmentSelection::Register(SegmentRegister::Ds),
                offset: 0x1234,
                width: MemoryWidth::Word,
            }
    }));
}

#[test]
fn repeated_string_accesses_use_address_size_and_are_conditional() {
    let instruction = decode_bytes(&[0xf3, 0xa5], CodeMode::Code32)
        .unwrap()
        .into_instruction();
    let semantics = I386Code32::semantics(&instruction, &point(0, AddressSize::Bits32)).unwrap();

    assert!(semantics.location_accesses.iter().any(|access| {
        matches!(
            access.location,
            Location::Memory(i386::MemoryLocation {
                offset: OffsetAddress::StringSource(AddressSize::Bits32),
                ..
            })
        ) && access.kind == AccessKind::Read
            && access.occurrence == AccessOccurrence::Conditional
    }));
    assert!(has_access(
        &semantics,
        Location::GeneralRegister(GeneralRegister::Doubleword(Register32::Ecx)),
        AccessKind::Write,
        AccessOccurrence::Conditional,
    ));
}

#[test]
fn code_size_profile_mismatch_fails_before_semantics_are_returned() {
    let instruction = decode_bytes(&[0xb8, 1, 0, 0, 0], CodeMode::Code32)
        .unwrap()
        .into_instruction();
    assert!(matches!(
        I386Code16::semantics(&instruction, &point(0, AddressSize::Bits16)),
        Err(SemanticError::Encode(
            i386::EncodeError::CodeModeMismatch { .. }
        ))
    ));
}

#[test]
fn taken_branch_preserves_the_post_instruction_interrupt_state() {
    let instruction = decode_bytes(&[0x75, 0x02], CodeMode::Code16)
        .unwrap()
        .into_instruction();
    let at = AnalysisPoint::new(
        CodeLocation::new(8, 0x1000),
        InterruptState::EnableAfterNextInstruction,
        AddressSize::Bits16,
    );
    let semantics = I386Code16::semantics(&instruction, &at).unwrap();

    assert_eq!(
        semantics.control_flow.fallthrough.unwrap().interrupt_state,
        InterruptState::Enabled
    );
    assert!(matches!(
        semantics.control_flow.action,
        ControlAction::Transfer {
            target: ControlTarget::Direct(AnalysisPoint {
                interrupt_state: InterruptState::Enabled,
                ..
            })
        }
    ));
}

#[test]
fn escape_register_commands_keep_external_coprocessor_state_opaque() {
    let instruction = decode_bytes(&[0xd8, 0xc1], CodeMode::Code16)
        .unwrap()
        .into_instruction();
    let semantics = I386Code16::semantics(&instruction, &point(0, AddressSize::Bits16)).unwrap();

    for kind in [AccessKind::Read, AccessKind::Write] {
        assert!(has_access(
            &semantics,
            Location::Implicit(ImplicitState::Coprocessor),
            kind,
            AccessOccurrence::Always,
        ));
    }
    assert!(
        semantics
            .location_accesses
            .iter()
            .all(|access| { access.location == Location::Implicit(ImplicitState::Coprocessor) })
    );
}

#[test]
fn repeated_comparisons_do_not_depend_on_the_incoming_zero_flag() {
    // 80386 PRM, p. 70. The count can suppress the comparison.
    // CMPS or SCAS produces ZF before REPE or REPNE tests it.
    use i386::Flag::{Direction, Zero};
    use typed_isa_core::{
        AccessKind::{Read, Write},
        AccessOccurrence::{Always, Conditional},
    };
    let at = point(0x1000, AddressSize::Bits32);
    for rep in [0xf2, 0xf3] {
        for opcode in [0xa6, 0xa7, 0xae, 0xaf] {
            for addr16 in [true, false] {
                let mut bytes = vec![rep];
                if addr16 {
                    bytes.push(0x67);
                }
                bytes.push(opcode);
                let (_, f) = I386Code32::decode_with_semantics(&bytes, &at).unwrap();
                let counter = if addr16 {
                    GeneralRegister::Word(Register16::Cx)
                } else {
                    GeneralRegister::Doubleword(Register32::Ecx)
                };
                assert!(has_access(
                    &f,
                    Location::GeneralRegister(counter),
                    Read,
                    Always
                ));
                assert!(has_access(
                    &f,
                    Location::GeneralRegister(counter),
                    Write,
                    Conditional
                ));
                assert!(has_access(&f, Location::Flag(Direction), Read, Conditional));
                assert!(
                    !f.location_accesses
                        .iter()
                        .any(|a| a.kind == Read && a.location == Location::Flag(Zero)),
                    "{bytes:02x?}"
                );
                assert!(has_access(&f, Location::Flag(Zero), Write, Conditional));
            }
        }
    }
    let (_, f) = I386Code32::decode_with_semantics(&[0xe1, 0], &at).unwrap();
    assert!(has_access(&f, Location::Flag(Zero), Read, Always));
}

#[test]
fn iopl_overlaps_only_the_whole_flags_and_itself() {
    use StorageRelation::*;
    use i386::Flag;
    let io = Location::IoPrivilegeLevel;
    for (other, expected) in [
        (io, Same),
        (Location::Flags, Overlapping),
        (Location::Flag(Flag::InterruptEnable), Disjoint),
        (Location::Flag(Flag::NestedTask), Disjoint),
    ] {
        assert_eq!(I386Code16::storage_relation(&io, &other), expected);
        assert_eq!(I386Code32::storage_relation(&other, &io), expected);
    }
}

#[test]
fn arpl_checks_the_destination_even_when_the_selector_is_not_raised() {
    use AccessOccurrence::{Always, Conditional};
    let at = point(0x10, AddressSize::Bits16);
    // PRM p. 263, ARPL word [1234h],CX.
    let (_, f) = I386Code16::decode_with_semantics(&[0x63, 0x0e, 0x34, 0x12], &at).unwrap();
    assert_eq!(f.static_references.len(), 2);
    for (r, expected) in f.static_references.iter().zip([
        (ReferenceKind::Read, Always),
        (ReferenceKind::Write, Conditional),
    ]) {
        assert_eq!((r.kind, r.occurrence), expected);
        assert!(matches!(
            r.target,
            Reference::Memory {
                offset: 0x1234,
                width: MemoryWidth::Word,
                ..
            }
        ));
    }
}
