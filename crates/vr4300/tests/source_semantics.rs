use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, ControlBoundary, DelaySlotExecution,
    ReferenceKind, StaticSemantics, StorageRelation,
};
use vr4300::{
    AnalysisPoint, Boundary, FloatingBinaryOperation, FloatingFormat, FloatingRegister, FpuState,
    GeneralRegister, ImplicitState, IndirectTarget, Instruction, Location, MemoryLocation,
    MemoryOperation, MemoryWidth, Reference, Vr4300Fr0, Vr4300Fr1,
};

const ADDRESS: u64 = 0x8000_0000;

#[test]
fn nec_branch_likely_annuls_only_the_not_taken_delay_slot() {
    let instruction = Instruction::EqualityBranch {
        condition: vr4300::EqualityCondition::Equal,
        likely: true,
        left: GeneralRegister::AT,
        right: GeneralRegister::ZERO,
        target: ADDRESS + 0x20,
    };
    let semantics = Vr4300Fr1::semantics(&instruction, &AnalysisPoint::new(ADDRESS)).unwrap();
    assert_eq!(
        semantics.control_flow.delay_slot.unwrap().execution,
        DelaySlotExecution::WhenTransferOccurs
    );
    assert_eq!(
        semantics.control_flow.fallthrough.unwrap().location,
        ADDRESS + 8
    );
}

#[test]
fn jalr_to_zero_discards_the_link_in_both_fr_modes() {
    // NEC VR4300 User's Manual, General-Purpose Registers and JALR.
    for fr in [vr4300::StatusFr::Zero, vr4300::StatusFr::One] {
        let facts = |word| {
            let op = vr4300::decode_word(word, ADDRESS, fr).unwrap();
            assert_eq!(vr4300::encode_word(&op, ADDRESS, fr), Ok(word));
            let at = AnalysisPoint::new(ADDRESS);
            match fr {
                vr4300::StatusFr::Zero => Vr4300Fr0::semantics(&op, &at),
                vr4300::StatusFr::One => Vr4300Fr1::semantics(&op, &at),
            }
            .unwrap()
        };
        let discarded = facts(0x0100_0009);
        assert_eq!(discarded, facts(0x0100_0008));
        assert!(matches!(
            discarded.control_flow.action,
            ControlAction::Transfer { .. }
        ));
        assert!(matches!(
            facts(0x0100_4809).control_flow.action,
            ControlAction::LinkedTransfer { .. }
        ));
    }
}

#[test]
fn jump_through_ra_remains_an_indirect_transfer() {
    let instruction = Instruction::JumpRegister {
        target: GeneralRegister::RA,
        link: None,
    };
    let semantics = Vr4300Fr1::semantics(&instruction, &AnalysisPoint::new(ADDRESS)).unwrap();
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
fn nec_fr_zero_pairs_overlap_where_fr_one_registers_are_disjoint() {
    let f0 = FloatingRegister::new(0).unwrap();
    let f1 = FloatingRegister::new(1).unwrap();
    let double_f0 = Instruction::MoveFromFpu {
        doubleword: true,
        destination: GeneralRegister::AT,
        source: f0,
    };
    let word_f1 = Instruction::MoveFromFpu {
        doubleword: false,
        destination: GeneralRegister::AT,
        source: f1,
    };

    let fr0_double = Vr4300Fr0::semantics(&double_f0, &AnalysisPoint::new(ADDRESS))
        .unwrap()
        .location_accesses
        .into_iter()
        .find(|access| matches!(access.location, Location::Floating(_)))
        .unwrap()
        .location;
    let fr0_word = Vr4300Fr0::semantics(&word_f1, &AnalysisPoint::new(ADDRESS))
        .unwrap()
        .location_accesses
        .into_iter()
        .find(|access| matches!(access.location, Location::Floating(_)))
        .unwrap()
        .location;
    let fr1_double = Vr4300Fr1::semantics(&double_f0, &AnalysisPoint::new(ADDRESS))
        .unwrap()
        .location_accesses
        .into_iter()
        .find(|access| matches!(access.location, Location::Floating(_)))
        .unwrap()
        .location;
    let fr1_word = Vr4300Fr1::semantics(&word_f1, &AnalysisPoint::new(ADDRESS))
        .unwrap()
        .location_accesses
        .into_iter()
        .find(|access| matches!(access.location, Location::Floating(_)))
        .unwrap()
        .location;

    assert_eq!(
        Vr4300Fr0::storage_relation(&fr0_double, &fr0_word),
        StorageRelation::Overlapping
    );
    assert_eq!(
        Vr4300Fr1::storage_relation(&fr1_double, &fr1_word),
        StorageRelation::Disjoint
    );
}

#[test]
fn nec_unaligned_load_reads_the_old_merge_destination() {
    let instruction = Instruction::Memory {
        operation: MemoryOperation::LoadWordLeft,
        register: GeneralRegister::AT,
        base: GeneralRegister::A0,
        offset: 1,
    };
    let semantics = Vr4300Fr1::semantics(&instruction, &AnalysisPoint::new(ADDRESS)).unwrap();
    assert!(semantics.location_accesses.iter().any(|access| {
        access.location == Location::GeneralRegister(GeneralRegister::AT)
            && access.kind == AccessKind::Read
    }));
    assert!(semantics.location_accesses.iter().any(|access| {
        matches!(
            access.location,
            Location::Memory(MemoryLocation {
                width: MemoryWidth::Merge(4),
                ..
            })
        )
    }));
}

#[test]
fn nec_store_conditional_tests_the_linked_reservation() {
    let instruction = Instruction::Memory {
        operation: MemoryOperation::StoreConditional,
        register: GeneralRegister::AT,
        base: GeneralRegister::A0,
        offset: 0,
    };
    let semantics = Vr4300Fr1::semantics(&instruction, &AnalysisPoint::new(ADDRESS)).unwrap();
    // NEC ch. 3 assigns the clear to ERET. SC only tests LLbit.
    let reservation: Vec<_> = semantics
        .location_accesses
        .iter()
        .filter(|a| a.location == Location::Implicit(ImplicitState::LoadLinkedReservation))
        .map(|a| (a.kind, a.occurrence))
        .collect();
    assert_eq!(reservation, [(AccessKind::Read, AccessOccurrence::Always)]);
    assert!(semantics.location_accesses.iter().any(|access| {
        matches!(access.location, Location::Memory(_))
            && access.kind == AccessKind::Write
            && access.occurrence == AccessOccurrence::Conditional
    }));
}

#[test]
fn nec_syscall_does_not_invent_an_architectural_resume_address() {
    let instruction = Instruction::SystemCall { code: 7 };
    let semantics = Vr4300Fr1::semantics(&instruction, &AnalysisPoint::new(ADDRESS)).unwrap();
    assert!(matches!(
        semantics.control_flow.action,
        ControlAction::Boundary(ControlBoundary::Trap {
            kind: Boundary::SystemCall(7),
            resume: None,
            ..
        })
    ));
}

#[test]
fn zero_based_memory_access_exposes_a_static_reference() {
    let instruction = Instruction::Memory {
        operation: MemoryOperation::LoadWord,
        register: GeneralRegister::AT,
        base: GeneralRegister::ZERO,
        offset: 0x20,
    };
    let semantics = Vr4300Fr1::semantics(&instruction, &AnalysisPoint::new(ADDRESS)).unwrap();
    assert!(semantics.static_references.iter().any(|reference| {
        reference.target
            == Reference::Memory {
                address: 0x20,
                byte_len: 4,
            }
            && reference.kind == ReferenceKind::Read
    }));
}

#[test]
fn fpu_move_does_not_claim_arithmetic_exception_state() {
    let instruction = Instruction::FloatingUnary {
        operation: vr4300::FloatingUnaryOperation::Move,
        format: FloatingFormat::Single,
        destination: FloatingRegister::new(0).unwrap(),
        source: FloatingRegister::new(2).unwrap(),
    };
    let semantics = Vr4300Fr1::semantics(&instruction, &AnalysisPoint::new(ADDRESS)).unwrap();
    assert!(
        !semantics
            .location_accesses
            .iter()
            .any(|access| { access.location == Location::FpuState(FpuState::ExceptionState) })
    );
}

#[test]
fn fpu_add_replaces_cause_but_keeps_sticky_flags_and_enables() {
    let instruction = Instruction::FloatingBinary {
        operation: FloatingBinaryOperation::Add,
        format: FloatingFormat::Double,
        destination: FloatingRegister::new(0).unwrap(),
        left: FloatingRegister::new(0).unwrap(),
        right: FloatingRegister::new(2).unwrap(),
    };
    let semantics = Vr4300Fr1::semantics(&instruction, &AnalysisPoint::new(ADDRESS)).unwrap();
    assert!(semantics.location_accesses.iter().any(|access| {
        access.location == Location::FpuState(FpuState::RoundingMode)
            && access.kind == AccessKind::Read
    }));
    for kind in [AccessKind::Read, AccessKind::Write] {
        assert!(semantics.location_accesses.iter().any(|access| {
            access.location == Location::FpuState(FpuState::ExceptionState)
                && access.kind == kind
                && access.occurrence == AccessOccurrence::Always
        }));
    }
}

#[test]
fn sequence_isolates_annulled_slots_and_status_writes() {
    use typed_isa_core::{Destination, EdgeKind};
    let branch = Instruction::EqualityBranch {
        condition: vr4300::EqualityCondition::Equal,
        likely: true,
        left: GeneralRegister::AT,
        right: GeneralRegister::ZERO,
        target: ADDRESS + 16,
    };
    let nop = vr4300::decode_word(0, ADDRESS + 4, vr4300::StatusFr::One).unwrap();
    let status = Instruction::MoveToCp0 {
        doubleword: false,
        source: GeneralRegister::T0,
        destination: vr4300::Cp0Register::Status,
    };
    let input = [&branch, &nop, &status, &nop, &nop];
    let code = Vr4300Fr1::analyze_sequence(
        input
            .into_iter()
            .enumerate()
            .map(|(i, ins)| (AnalysisPoint::new(ADDRESS + 4 * i as u64), ins)),
    )
    .unwrap();
    assert_eq!(code.basic_blocks(), [0..1, 1..2, 2..3, 3..4, 4..5]);
    assert!(code.edges().iter().any(|edge| edge.source == 0
        && edge.kind == EdgeKind::DelaySlot(DelaySlotExecution::WhenTransferOccurs)
        && edge.destination == Destination::Internal(1)));
    assert!(code.edges().iter().any(|edge| edge.source == 0
        && edge.kind == EdgeKind::Fallthrough
        && edge.destination == Destination::Internal(2)));
    assert!(
        code.edges()
            .iter()
            .any(|edge| edge.source == 2 && edge.destination == Destination::ProfileUnavailable(3))
    );
    assert_eq!(
        code.direct_transfers().next().unwrap().destination,
        Destination::Internal(4)
    );
}

// NEC U10504EJ7V0UM00 pp. 557–558, 593–596, 607. A result whose
// upper bits become undefined also destroys the old value of those bits.
fn floating_ranges(word: u32, fr: vr4300::StatusFr, kind: AccessKind) -> Vec<(u16, u8)> {
    let i = vr4300::decode_word(word, ADDRESS, fr).unwrap();
    let at = AnalysisPoint::new(ADDRESS);
    let effects = match fr {
        vr4300::StatusFr::Zero => Vr4300Fr0::semantics(&i, &at),
        vr4300::StatusFr::One => Vr4300Fr1::semantics(&i, &at),
    }
    .unwrap();
    effects
        .location_accesses
        .into_iter()
        .filter(|access| access.kind == kind)
        .filter_map(|access| match access.location {
            Location::Floating(storage) => Some((storage.byte_offset, storage.byte_len)),
            _ => None,
        })
        .collect()
}

#[test]
fn nec_transfer_words_invalidate_only_the_selected_fgr() {
    use vr4300::StatusFr::{One, Zero};
    // LWC1 and MTC1 to FGR 3 in both modes.
    for word in [0xc483_0004, 0x4484_1800] {
        assert_eq!(floating_ranges(word, Zero, AccessKind::Write), [(12, 4)]);
        assert_eq!(floating_ranges(word, One, AccessKind::Write), [(24, 8)]);
    }
    // SWC1 and MFC1 consume only the low half even when FR=1.
    for word in [0xe483_0004, 0x4404_1800] {
        assert_eq!(floating_ranges(word, Zero, AccessKind::Read), [(12, 4)]);
        assert_eq!(floating_ranges(word, One, AccessKind::Read), [(24, 4)]);
    }
    let at = AnalysisPoint::new(ADDRESS);
    for word in [0xc483_0004, 0xe483_0004] {
        let i = vr4300::decode_word(word, ADDRESS, One).unwrap();
        let memory: Vec<_> = Vr4300Fr1::semantics(&i, &at)
            .unwrap()
            .location_accesses
            .into_iter()
            .filter_map(|a| match a.location {
                Location::Memory(mem) => Some(mem.width),
                _ => None,
            })
            .collect();
        assert_eq!(memory, [MemoryWidth::Known(4)]);
    }
}

#[test]
fn nec_store_fpr_invalidates_the_pair_even_for_a_single_result() {
    use vr4300::StatusFr::{One, Zero};
    // ADD.S, MOV.S, TRUNC.W.S, CVT.S.D, CVT.W.D to FPR 2.
    for word in [
        0x4606_2080,
        0x4600_2086,
        0x4600_208d,
        0x4620_20a0,
        0x4620_20a4,
    ] {
        assert_eq!(floating_ranges(word, Zero, AccessKind::Write), [(8, 8)]);
        assert_eq!(floating_ranges(word, One, AccessKind::Write), [(16, 8)]);
    }
    assert_eq!(
        floating_ranges(0x4600_2086, Zero, AccessKind::Read),
        [(16, 4)]
    );
    assert_eq!(
        floating_ranges(0x4600_2086, One, AccessKind::Read),
        [(32, 4)]
    );
    assert_eq!(
        floating_ranges(0x4620_20a0, Zero, AccessKind::Read),
        [(16, 8)]
    );
}
