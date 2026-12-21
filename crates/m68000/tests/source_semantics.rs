use m68000::{
    AddressRegister, AddressRegisterLocation, AnalysisPoint, Boundary, BranchDisplacement,
    BranchKind, CodeLocation, ConditionCode, DataRegister, EffectiveAddress, Instruction, Location,
    Mc68000, MemoryAddress, MovePeripheralDirection, OperandSize, PrivilegeMode, Reference,
};
use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, LocationAccess, ReferenceKind, StaticReference,
    StaticSemantics, StorageRelation,
};

// Normative source: Motorola, M68000 8-/16-/32-Bit Microprocessors User's
// Manual, Ninth Edition, sections 2, 3, 6, and 8. These assertions transcribe
// individual architectural effects rather than production implementation data.
//
// https://www.nxp.com/docs/en/reference-manual/MC68000UM.pdf

fn point(privilege: PrivilegeMode) -> AnalysisPoint {
    AnalysisPoint::new(CodeLocation::new(0x1000), privilege)
}

#[test]
fn movem_pc_base_follows_the_register_mask() {
    // M68000PRM §§2.2.11–12 and MOVEM instruction format. The PC names
    // the effective address extension word at $1004, following the mask.
    let at = point(PrivilegeMode::Supervisor);
    let read = |bytes: [u8; 6]| {
        let ins = m68000::decode_bytes(&bytes).unwrap().instruction;
        Mc68000::semantics(&ins, &at).unwrap()
    };
    // MOVEM.L (8,PC),D0-D1
    let direct = read([0x4c, 0xfa, 0, 3, 0, 8]);
    assert!(direct.static_references.contains(&StaticReference {
        target: Reference::Memory {
            address: 0x100c,
            byte_len: 8
        },
        kind: ReferenceKind::Read,
        occurrence: AccessOccurrence::Always,
    }));
    // MOVEM.W (-8,PC,D1.W),D0-D1
    let indexed = read([0x4c, 0xbb, 0, 3, 0x10, 0xf8]);
    assert!(indexed.location_accesses.iter().any(|a| matches!(
        a.location,
        Location::Memory(m68000::MemoryLocation {
            address: MemoryAddress::ProgramCounterIndexed {
                base: 0x1004,
                displacement: -8,
                ..
            },
            element_count: 2,
            element_byte_len: 2,
            ..
        })
    )));
}

fn data_accesses(
    accesses: &[LocationAccess<Location>],
    target: DataRegister,
) -> Vec<(AccessKind, u8)> {
    accesses
        .iter()
        .filter_map(|a| match a.location {
            Location::DataRegister { register, byte_len } if register == target => {
                Some((a.kind, byte_len))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn movem_word_load_replaces_the_whole_register_but_stores_only_read_the_low_word() {
    // M68000PRM 4-128. The memory element is a word in both directions.
    // Only the load sign-extends its result to the entire destination.
    for (opcode, width) in [(0x90, 2), (0xd0, 4)] {
        for load in [false, true] {
            let raw = [if load { 0x4c } else { 0x48 }, opcode, 0, 1];
            let op = m68000::decode_bytes(&raw).unwrap().instruction;
            let facts = Mc68000::semantics(&op, &point(PrivilegeMode::User)).unwrap();
            let data = data_accesses(&facts.location_accesses, DataRegister::D0);
            let expected = if load {
                (AccessKind::Write, 4)
            } else {
                (AccessKind::Read, width)
            };
            assert_eq!(data, [expected], "{op:?}");
            assert!(facts.location_accesses.iter().any(|a| matches!(
                a.location, Location::Memory(m) if m.element_byte_len == width
            )));
        }
    }
}

#[test]
fn brief_data_index_reads_only_the_selected_width() {
    // M68000PRM §§2.2.7 and 2.2.12. MOVE.W (0,A0,D1.W/L),D0
    // and MOVE.W (0,PC,D1.W/L),D0 select the same register part.
    for mode in [0x30, 0x3b] {
        for (extension, width) in [(0x10, 2), (0x18, 4)] {
            let op = m68000::decode_bytes(&[0x30, mode, extension, 0])
                .unwrap()
                .instruction;
            let facts = Mc68000::semantics(&op, &point(PrivilegeMode::User)).unwrap();
            let widths = data_accesses(&facts.location_accesses, DataRegister::D1);
            assert_eq!(widths, [(AccessKind::Read, width)], "{op:?}");
        }
    }
}

#[test]
fn external_memory_is_not_internal_register_storage() {
    let at = point(PrivilegeMode::Supervisor);
    let facts = Mc68000::semantics(
        &Instruction::MoveFromStatus {
            destination: EffectiveAddress::AddressPredecrement(AddressRegister::A7),
        },
        &at,
    )
    .unwrap();
    let m = facts
        .location_accesses
        .iter()
        .find(|a| matches!(a.location, Location::Memory(_)))
        .unwrap()
        .location;
    let stack = at.address_register(AddressRegister::A7);
    assert_eq!(stack, AddressRegisterLocation::SupervisorStackPointer);
    for register in [
        Location::AddressRegister(stack),
        Location::DataRegister {
            register: DataRegister::D0,
            byte_len: 2,
        },
        Location::StatusRegister,
    ] {
        assert_eq!(
            Mc68000::storage_relation(&register, &m),
            StorageRelation::Disjoint
        );
        assert_eq!(
            Mc68000::storage_relation(&m, &register),
            StorageRelation::Disjoint
        );
    }
    assert!(facts.may_write::<Mc68000>(&Location::AddressRegister(stack)));
    assert!(!facts.may_write::<Mc68000>(&Location::StatusRegister));
}

fn has_access(
    accesses: &[LocationAccess<Location>],
    location: Location,
    kind: AccessKind,
    occurrence: AccessOccurrence,
) -> bool {
    accesses.contains(&LocationAccess {
        location,
        kind,
        occurrence,
    })
}

#[test]
fn branches_use_the_word_after_the_opcode_as_the_displacement_base() {
    let branch = Instruction::Branch {
        kind: BranchKind::Always,
        displacement: BranchDisplacement::Word(-4),
    };
    let semantics = Mc68000::semantics(&branch, &point(PrivilegeMode::Supervisor)).unwrap();
    assert!(matches!(
        semantics.control_flow.action,
        ControlAction::Transfer {
            target: typed_isa_core::ControlTarget::Direct(target)
        } if target.location == CodeLocation::new(0x0ffe)
    ));
    assert_eq!(semantics.control_flow.fallthrough, None);
}

#[test]
fn a7_selects_physical_usp_or_ssp_and_unknown_mode_preserves_alias_uncertainty() {
    let instruction = Instruction::Move {
        size: OperandSize::Long,
        source: EffectiveAddress::AddressPostincrement(AddressRegister::A7),
        destination: EffectiveAddress::DataRegister(DataRegister::D0),
    };
    let user = Mc68000::semantics(&instruction, &point(PrivilegeMode::User)).unwrap();
    assert!(has_access(
        &user.location_accesses,
        Location::AddressRegister(AddressRegisterLocation::UserStackPointer),
        AccessKind::Write,
        AccessOccurrence::Always,
    ));
    let supervisor = Mc68000::semantics(&instruction, &point(PrivilegeMode::Supervisor)).unwrap();
    assert!(has_access(
        &supervisor.location_accesses,
        Location::AddressRegister(AddressRegisterLocation::SupervisorStackPointer),
        AccessKind::Write,
        AccessOccurrence::Always,
    ));
    assert_eq!(
        Mc68000::storage_relation(
            &Location::AddressRegister(AddressRegisterLocation::ActiveStackPointerUnknown),
            &Location::AddressRegister(AddressRegisterLocation::UserStackPointer),
        ),
        StorageRelation::Unknown,
    );
}

#[test]
fn partial_data_register_views_overlap_without_becoming_identical() {
    let byte = Location::DataRegister {
        register: DataRegister::D3,
        byte_len: 1,
    };
    let word = Location::DataRegister {
        register: DataRegister::D3,
        byte_len: 2,
    };
    let other = Location::DataRegister {
        register: DataRegister::D4,
        byte_len: 1,
    };
    assert_eq!(
        Mc68000::storage_relation(&byte, &word),
        StorageRelation::Overlapping
    );
    assert_eq!(
        Mc68000::storage_relation(&byte, &other),
        StorageRelation::Disjoint
    );
}

#[test]
fn absolute_reads_and_lea_addresses_are_distinct_static_reference_kinds() {
    let read = Instruction::Move {
        size: OperandSize::Word,
        source: EffectiveAddress::AbsoluteLong(0x1234_5678),
        destination: EffectiveAddress::DataRegister(DataRegister::D0),
    };
    let read_semantics = Mc68000::semantics(&read, &point(PrivilegeMode::Supervisor)).unwrap();
    assert!(read_semantics.static_references.contains(&StaticReference {
        target: Reference::Memory {
            address: 0x1234_5678,
            byte_len: 2,
        },
        kind: ReferenceKind::Read,
        occurrence: AccessOccurrence::Always,
    }));

    let lea = Instruction::LoadEffectiveAddress {
        source: EffectiveAddress::AbsoluteLong(0x1234_5678),
        destination: AddressRegister::A0,
    };
    let lea_semantics = Mc68000::semantics(&lea, &point(PrivilegeMode::Supervisor)).unwrap();
    assert!(lea_semantics.static_references.contains(&StaticReference {
        target: Reference::Address(0x1234_5678),
        kind: ReferenceKind::Address,
        occurrence: AccessOccurrence::Always,
    }));
}

#[test]
fn movep_exposes_noncontiguous_even_addressed_bytes() {
    let instruction = Instruction::MovePeripheral {
        size: m68000::AddressSize::Long,
        direction: MovePeripheralDirection::RegisterToMemory,
        data_register: DataRegister::D2,
        address_register: AddressRegister::A1,
        displacement: 8,
    };
    let semantics = Mc68000::semantics(&instruction, &point(PrivilegeMode::Supervisor)).unwrap();
    assert!(semantics.location_accesses.iter().any(|access| {
        matches!(
            access,
            LocationAccess {
                location: Location::Memory(memory),
                kind: AccessKind::Write,
                occurrence: AccessOccurrence::Always,
            } if memory.address == MemoryAddress::Displacement {
                base: AddressRegisterLocation::Register(AddressRegister::A1),
                displacement: 8,
            } && memory.element_byte_len == 1 && memory.element_count == 4 && memory.stride == 2
        )
    }));
}

#[test]
fn trapv_has_conditional_exception_storage_and_a_normal_fallthrough() {
    let semantics = Mc68000::semantics(
        &Instruction::TrapOnOverflow,
        &point(PrivilegeMode::Supervisor),
    )
    .unwrap();
    assert!(matches!(
        semantics.control_flow.action,
        ControlAction::Boundary(typed_isa_core::ControlBoundary::Trap {
            kind: Boundary::TrapOnOverflow,
            ..
        })
    ));
    assert_eq!(
        semantics.control_flow.fallthrough.unwrap().location,
        CodeLocation::new(0x1002),
    );
    assert!(has_access(
        &semantics.location_accesses,
        Location::ConditionCode(ConditionCode::Overflow),
        AccessKind::Read,
        AccessOccurrence::Always,
    ));
    assert!(semantics.location_accesses.iter().any(|access| {
        access.kind == AccessKind::Write
            && access.occurrence == AccessOccurrence::Conditional
            && matches!(access.location, Location::Memory(_))
    }));
}
