use allegrex::{
    Allegrex, AnalysisPoint, DestinationPrefixLane, DestinationPrefixState, DestinationSaturation,
    FpuState, GeneralRegister, ImplicitState, IndirectTarget, Location, MemoryLocation,
    MemoryWidth, Reference, SemanticError, SourcePrefixConstant, SourcePrefixLane,
    SourcePrefixState, SourcePrefixValue, SystemControlRegister, VectorComponent, VectorRegister,
    VectorSize, VfpuConditionBit, VfpuControlRegister, VfpuForm, VfpuInstruction, VfpuOperands,
    VfpuOperation, VfpuPrefixState, decode_word,
};
use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, ControlBoundary, DelaySlotExecution,
    ReferenceKind, StaticSemantics, StorageRelation,
};

const ADDRESS: u32 = 0x0880_0000;

fn semantics(word: u32) -> allegrex::InstructionSemantics {
    let instruction = decode_word(word, ADDRESS).unwrap();
    Allegrex::semantics(
        &instruction,
        &AnalysisPoint::new(ADDRESS, VfpuPrefixState::inactive()),
    )
    .unwrap()
}

#[test]
fn sony_likely_branch_annuls_only_the_not_taken_delay_slot() {
    let semantics = semantics(0x5020_0001); // beql $at, $zero, ADDRESS + 8
    assert_eq!(
        semantics.control_flow.delay_slot.unwrap().execution,
        DelaySlotExecution::WhenTransferOccurs
    );
    assert_eq!(
        semantics.control_flow.fallthrough,
        Some(AnalysisPoint::new(ADDRESS + 8, VfpuPrefixState::inactive()))
    );
    assert!(semantics.static_references.is_empty());
}

#[test]
fn sony_linked_jump_returns_after_the_delay_slot() {
    let semantics = semantics(0x0e20_0008); // jal 0x0880_0020
    assert!(matches!(
        semantics.control_flow.action,
        ControlAction::LinkedTransfer {
            return_site: AnalysisPoint {
                location: 0x0880_0008,
                ..
            },
            ..
        }
    ));
}

#[test]
fn jalr_to_zero_keeps_the_vfpu_slot_context_without_a_link() {
    let discarded = semantics(0x0100_0009);
    let jr = semantics(0x0100_0008);
    assert_eq!(discarded, jr);
    assert!(matches!(
        discarded.control_flow.action,
        ControlAction::Transfer { .. }
    ));
    assert!(matches!(
        semantics(0x0100_4809).control_flow.action,
        ControlAction::LinkedTransfer { .. }
    ));
}

#[test]
fn jump_through_ra_remains_an_indirect_transfer() {
    let semantics = semantics(0x03e0_0008); // jr $ra
    assert_eq!(
        semantics.control_flow.action,
        ControlAction::Transfer {
            target: typed_isa_core::ControlTarget::Indirect(IndirectTarget::Register(
                GeneralRegister::RA,
            )),
        }
    );
    assert!(semantics.static_references.is_empty());
}

#[test]
fn sony_merge_load_and_conditional_store_preserve_hidden_inputs() {
    let load = semantics(0x8881_0001); // lwl $at, 1($a0)
    assert!(load.location_accesses.iter().any(|access| {
        access.location == Location::GeneralRegister(GeneralRegister::AT)
            && access.kind == AccessKind::Read
    }));
    assert!(load.location_accesses.iter().any(|access| {
        matches!(
            access.location,
            Location::Memory(MemoryLocation {
                width: MemoryWidth::Merge(4),
                ..
            })
        )
    }));

    let store = semantics(0xe081_0000); // sc $at, 0($a0)
    // ALLEGREX manual pp. 42, 131–132. LL sets LLbit, SC samples
    // it, and ERET clears it on both exception-return paths.
    for (word, kind) in [
        (0xc081_0000, AccessKind::Write),
        (0xe081_0000, AccessKind::Read),
        (0x4200_0018, AccessKind::Write),
    ] {
        let effects: Vec<_> = semantics(word)
            .location_accesses
            .into_iter()
            .filter(|a| a.location == Location::Implicit(ImplicitState::LoadLinkedReservation))
            .map(|a| (a.kind, a.occurrence))
            .collect();
        assert_eq!(effects, [(kind, AccessOccurrence::Always)], "{word:08x}");
    }
    assert!(store.location_accesses.iter().any(|access| {
        matches!(access.location, Location::Memory(_))
            && access.kind == AccessKind::Write
            && access.occurrence == AccessOccurrence::Conditional
    }));
}

#[test]
fn sony_zero_based_load_exposes_a_static_memory_reference() {
    let semantics = semantics(0x8c01_0020); // lw $at, 0x20($zero)
    assert!(semantics.static_references.iter().any(|reference| {
        reference.target
            == Reference::Memory {
                address: 0x20,
                byte_len: 4,
            }
            && reference.kind == ReferenceKind::Read
            && reference.occurrence == AccessOccurrence::Always
    }));
}

#[test]
fn sony_trap_reads_status_and_does_not_invent_a_resume_address() {
    let semantics = semantics(0x0000_004c); // syscall 1
    assert!(matches!(
        semantics.control_flow.action,
        ControlAction::Boundary(ControlBoundary::Trap { resume: None, .. })
    ));
    let status = Location::SystemControl(SystemControlRegister::new(12).unwrap());
    for kind in [AccessKind::Read, AccessKind::Write] {
        assert!(
            semantics
                .location_accesses
                .iter()
                .any(|access| access.location == status && access.kind == kind)
        );
    }
}

#[test]
fn sony_fpu_compare_updates_condition_and_possible_exception_state() {
    let semantics = semantics(0x4600_0032); // c.eq.s $f0, $f0
    assert!(semantics.location_accesses.iter().any(|access| {
        access.location == Location::FpuState(FpuState::Condition)
            && access.kind == AccessKind::Write
            && access.occurrence == AccessOccurrence::Always
    }));
    assert!(semantics.location_accesses.iter().any(|access| {
        access.location == Location::FpuState(FpuState::ExceptionState)
            && access.kind == AccessKind::Write
            && access.occurrence == AccessOccurrence::Conditional
    }));
}

#[test]
fn sony_vfpu_condition_bits_and_whole_register_preserve_overlap() {
    let semantics = semantics(0x4900_0001); // bvf 0, ADDRESS + 8
    let bit = Location::VfpuCondition(VfpuConditionBit::new(0).unwrap());
    assert!(semantics.location_accesses.iter().any(|access| {
        access.location == bit
            && access.kind == AccessKind::Read
            && access.occurrence == AccessOccurrence::Always
    }));
    assert_eq!(
        Allegrex::storage_relation(&Location::VfpuControl(VfpuControlRegister::Condition), &bit,),
        StorageRelation::Overlapping
    );
}

#[test]
fn sony_vfpu_arithmetic_exposes_prefix_inputs_without_claiming_physical_aliases() {
    let semantics = semantics(0x6000_0080); // vadd.p C000, C000, C000
    for control in [
        VfpuControlRegister::SourcePrefix,
        VfpuControlRegister::TargetPrefix,
        VfpuControlRegister::DestinationPrefix,
    ] {
        assert!(semantics.location_accesses.iter().any(|access| {
            access.location == Location::VfpuControl(control) && access.kind == AccessKind::Read
        }));
    }
    let views: Vec<_> = semantics
        .location_accesses
        .iter()
        .filter_map(|access| {
            matches!(access.location, Location::VfpuVectorLane { .. }).then_some(access.location)
        })
        .collect();
    assert!(!views.is_empty());
    assert_eq!(
        Allegrex::storage_relation(&views[0], &views[0]),
        StorageRelation::Same
    );
}

fn source_constant(value: SourcePrefixConstant) -> SourcePrefixLane {
    SourcePrefixLane {
        value: SourcePrefixValue::Constant(value),
        negate: false,
    }
}

fn destination_lane(mask: bool) -> DestinationPrefixLane {
    DestinationPrefixLane {
        saturation: DestinationSaturation::None,
        mask,
    }
}

fn vadd_pair() -> allegrex::Instruction {
    allegrex::Instruction::Vfpu(
        VfpuInstruction::new(
            VfpuForm::new(VfpuOperation::Add, Some(VectorSize::Pair)).unwrap(),
            VfpuOperands::ThreeVectors {
                destination: VectorRegister::new(0).unwrap(),
                left: VectorRegister::new(1).unwrap(),
                right: VectorRegister::new(2).unwrap(),
            },
        )
        .unwrap(),
    )
}

#[test]
fn known_vfpu_prefixes_select_source_components_and_destination_masks() {
    let constant = source_constant(SourcePrefixConstant::One);
    let prefixes = VfpuPrefixState {
        source: SourcePrefixState::Known([constant; 4]),
        target: SourcePrefixState::Inactive,
        destination: DestinationPrefixState::Known([
            destination_lane(true),
            destination_lane(false),
            destination_lane(false),
            destination_lane(false),
        ]),
    };
    let semantics =
        Allegrex::semantics(&vadd_pair(), &AnalysisPoint::new(ADDRESS, prefixes)).unwrap();

    assert!(!semantics.location_accesses.iter().any(|access| {
        matches!(
            access.location,
            Location::VfpuVectorLane { register, .. }
                if register == VectorRegister::new(1).unwrap()
        )
    }));
    assert!(semantics.location_accesses.iter().any(|access| {
        access.kind == AccessKind::Read
            && access.location
                == Location::VfpuVectorLane {
                    register: VectorRegister::new(2).unwrap(),
                    size: VectorSize::Pair,
                    component: VectorComponent::X,
                }
    }));
    assert!(!semantics.location_accesses.iter().any(|access| {
        access.kind == AccessKind::Write
            && access.location
                == Location::VfpuVectorLane {
                    register: VectorRegister::new(0).unwrap(),
                    size: VectorSize::Pair,
                    component: VectorComponent::X,
                }
    }));
    assert!(semantics.location_accesses.iter().any(|access| {
        access.kind == AccessKind::Write
            && access.location
                == Location::VfpuVectorLane {
                    register: VectorRegister::new(0).unwrap(),
                    size: VectorSize::Pair,
                    component: VectorComponent::Y,
                }
    }));
    assert_eq!(
        semantics.control_flow.fallthrough.unwrap().prefixes,
        VfpuPrefixState::inactive()
    );
}

#[test]
fn pair_swizzles_require_live_inputs_in_range_but_allow_constants() {
    let add = decode_word(0x6008_0480, ADDRESS + 4).unwrap(); // VADD.P C000,C100,C200
    let apply = |prefix| {
        let next = semantics(prefix).control_flow.fallthrough.unwrap();
        Allegrex::semantics(&add, &next)
    };
    assert!(matches!(
        apply(0xdc00_00ec), // [x,w,z,w]
        Err(SemanticError::ProhibitedPrefix {
            control: VfpuControlRegister::SourcePrefix,
            ..
        })
    ));
    assert!(apply(0xdc00_00e4).is_ok()); // [x,y,z,w]
    assert!(apply(0xdc00_20ec).is_ok()); // [x,1/2,z,w]
}

#[test]
fn unknown_source_selectors_are_bounded_only_for_full_vectors() {
    let at = AnalysisPoint::new(ADDRESS, VfpuPrefixState::unknown());
    assert!(matches!(
        Allegrex::semantics(&vadd_pair(), &at),
        Err(SemanticError::ProhibitedPrefix {
            control: VfpuControlRegister::SourcePrefix,
            ..
        })
    ));
    let quad = decode_word(0x6002_8180, ADDRESS).unwrap();
    let semantics = Allegrex::semantics(&quad, &at).unwrap();

    assert!(semantics.location_accesses.iter().any(|access| {
        access.location
            == Location::VfpuVectorLane {
                register: VectorRegister::new(1).unwrap(),
                size: VectorSize::Quad,
                component: VectorComponent::W,
            }
            && access.kind == AccessKind::Read
            && access.occurrence == AccessOccurrence::Conditional
    }));
    assert!(semantics.location_accesses.iter().any(|access| {
        access.location
            == Location::VfpuVectorLane {
                register: VectorRegister::new(0).unwrap(),
                size: VectorSize::Quad,
                component: VectorComponent::X,
            }
            && access.kind == AccessKind::Write
            && access.occurrence == AccessOccurrence::Conditional
    }));
}

#[test]
fn source_prefix_instruction_carries_known_state_to_its_successor() {
    let lane = SourcePrefixLane {
        value: SourcePrefixValue::Component {
            component: VectorComponent::Y,
            absolute: false,
        },
        negate: false,
    };
    let instruction = allegrex::Instruction::Vfpu(
        VfpuInstruction::new(
            VfpuForm::new(VfpuOperation::SourcePrefix, None).unwrap(),
            VfpuOperands::SourcePrefix { lanes: [lane; 4] },
        )
        .unwrap(),
    );
    let semantics = Allegrex::semantics(
        &instruction,
        &AnalysisPoint::new(ADDRESS, VfpuPrefixState::inactive()),
    )
    .unwrap();

    assert_eq!(
        semantics.control_flow.fallthrough.unwrap().prefixes.source,
        SourcePrefixState::Known([lane; 4])
    );

    // BEQ $at, $zero has two possible successors. Both see the slot prefix, though
    // the owner alone cannot claim any post-slot prefix.
    let code = [
        (ADDRESS, decode_word(0x1020_0003, ADDRESS).unwrap()),
        (ADDRESS + 4, instruction),
    ];
    let flow = typed_isa_core::FlowGraph::<Allegrex>::propagate_with_slots(
        &code,
        AnalysisPoint::new(ADDRESS, VfpuPrefixState::inactive()),
        |_, _| true,
    )
    .unwrap();
    let successors = flow.external_successors(1).unwrap();
    assert_eq!(successors.len(), 2);
    for location in [ADDRESS + 8, ADDRESS + 16] {
        assert!(successors.contains(&AnalysisPoint::new(
            location,
            VfpuPrefixState {
                source: SourcePrefixState::Known([lane; 4]),
                ..VfpuPrefixState::inactive()
            }
        )));
    }
}

#[test]
fn manual_prohibited_prefix_combinations_fail_closed() {
    let constant = source_constant(SourcePrefixConstant::One);
    let prefixes = VfpuPrefixState {
        source: SourcePrefixState::Known([constant; 4]),
        ..VfpuPrefixState::inactive()
    };
    let matrix_multiply = decode_word(0xf008_2480, ADDRESS).unwrap(); // vmmul.p
    assert!(matches!(
        Allegrex::semantics(&matrix_multiply, &AnalysisPoint::new(ADDRESS, prefixes)),
        Err(SemanticError::ProhibitedPrefix {
            control: VfpuControlRegister::SourcePrefix,
            ..
        })
    ));

    let absolute = decode_word(0xd001_0080, ADDRESS).unwrap(); // vabs.p
    assert!(matches!(
        Allegrex::semantics(&absolute, &AnalysisPoint::new(ADDRESS, prefixes)),
        Err(SemanticError::ProhibitedPrefix {
            control: VfpuControlRegister::SourcePrefix,
            ..
        })
    ));
}

#[test]
fn no_effect_vfpu_instruction_does_not_consume_pending_prefixes() {
    let lane = SourcePrefixLane {
        value: SourcePrefixValue::Component {
            component: VectorComponent::Y,
            absolute: false,
        },
        negate: false,
    };
    let prefixes = VfpuPrefixState {
        source: SourcePrefixState::Known([lane; 4]),
        ..VfpuPrefixState::inactive()
    };
    let no_operation = decode_word(0xffff_0000, ADDRESS).unwrap(); // vnop
    let semantics =
        Allegrex::semantics(&no_operation, &AnalysisPoint::new(ADDRESS, prefixes)).unwrap();

    assert_eq!(
        semantics.control_flow.fallthrough.unwrap().prefixes,
        prefixes
    );
    assert!(
        !semantics
            .location_accesses
            .iter()
            .any(|access| matches!(access.location, Location::VfpuControl(_)))
    );
}
