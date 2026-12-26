use sh4::{
    AnalysisPoint, BankedRegister, FloatBank, FloatLaneBank, FpscrState, FpuPrecision,
    FpuTransferSize, GeneralRegisterBank, GeneralRegisterLocation, Instruction, Location, Register,
    SemanticError, Sh4Pr0Sz0, VectorRegister,
};
use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, ControlTarget, LocationAccess, StaticSemantics,
    StorageRelation,
};

// Normative source: STMicroelectronics and Hitachi, SH-4 32-bit CPU Core
// Architecture, ADCS 7182230F. These assertions transcribe the architectural
// effects in the individual instruction descriptions; they are independent of
// the production decoder and semantic dispatch table.
//
// https://www.st.com/resource/en/user_manual/cd00147165-sh-4-32-bit-cpu-core-architecture-stmicroelectronics.pdf

fn point(general_bank: GeneralRegisterBank, float_bank: FloatBank) -> AnalysisPoint {
    AnalysisPoint::for_profile::<Sh4Pr0Sz0>(0x1000, general_bank, float_bank)
}

fn has_access(accesses: &[LocationAccess<Location>], location: Location, kind: AccessKind) -> bool {
    accesses.contains(&LocationAccess {
        location,
        kind,
        occurrence: AccessOccurrence::Always,
    })
}

#[test]
fn banked_register_operands_name_the_bank_opposite_sr_rb() {
    let instruction = Instruction::StcBank {
        bank: BankedRegister::R3,
        rn: Register::R10,
    };

    let primary = Sh4Pr0Sz0::semantics(
        &instruction,
        &point(GeneralRegisterBank::Primary, FloatBank::Primary),
    )
    .unwrap();
    assert!(has_access(
        &primary.location_accesses,
        Location::General(GeneralRegisterLocation::Banked(BankedRegister::R3)),
        AccessKind::Read,
    ));

    let banked = Sh4Pr0Sz0::semantics(
        &instruction,
        &point(GeneralRegisterBank::Banked, FloatBank::Primary),
    )
    .unwrap();
    assert!(has_access(
        &banked.location_accesses,
        Location::General(GeneralRegisterLocation::Primary(Register::R3)),
        AccessKind::Read,
    ));
    assert!(has_access(
        &banked.location_accesses,
        Location::General(GeneralRegisterLocation::Primary(Register::R10)),
        AccessKind::Write,
    ));

    let unresolved = Location::General(GeneralRegisterLocation::OppositeUnknown(Register::R3));
    assert_eq!(
        Sh4Pr0Sz0::storage_relation(
            &unresolved,
            &Location::General(GeneralRegisterLocation::Primary(Register::R3)),
        ),
        StorageRelation::Unknown,
    );
    assert_eq!(
        Sh4Pr0Sz0::storage_relation(
            &unresolved,
            &Location::General(GeneralRegisterLocation::Banked(BankedRegister::R3)),
        ),
        StorageRelation::Unknown,
    );
}

#[test]
fn fpscr_control_writes_update_or_invalidate_successor_decode_state() {
    let initial = point(GeneralRegisterBank::Primary, FloatBank::Primary);

    let size_change = Sh4Pr0Sz0::semantics(&Instruction::Fschg, &initial).unwrap();
    let size_successor = size_change.control_flow.fallthrough.unwrap();
    assert_eq!(
        size_successor.fpscr,
        Some(FpscrState::new(FpuPrecision::Single, FpuTransferSize::Pair,)),
    );

    let bank_change = Sh4Pr0Sz0::semantics(&Instruction::Frchg, &initial).unwrap();
    assert_eq!(
        bank_change.control_flow.fallthrough.unwrap().float_bank,
        FloatBank::Alternate,
    );

    let unknown = Sh4Pr0Sz0::semantics(&Instruction::LdsFpscr { rm: Register::R2 }, &initial)
        .unwrap()
        .control_flow
        .fallthrough
        .unwrap();
    assert_eq!(unknown.fpscr, None);
    assert_eq!(unknown.float_bank, FloatBank::Unknown);
    assert_eq!(
        Sh4Pr0Sz0::semantics(&Instruction::Nop, &unknown),
        Err(SemanticError::UnavailableDecodeState),
    );
}

#[test]
fn delayed_transfer_defers_post_slot_float_context_until_slot_composition() {
    let initial = point(GeneralRegisterBank::Primary, FloatBank::Primary);
    let semantics = Sh4Pr0Sz0::semantics(&Instruction::Bra { disp: 2 }, &initial).unwrap();
    let slot = semantics.control_flow.delay_slot.unwrap().point;
    assert_eq!(slot.general_bank, GeneralRegisterBank::Primary);
    assert_eq!(slot.float_bank, FloatBank::Primary);
    assert_eq!(slot.fpscr, initial.fpscr);

    let target = match semantics.control_flow.action {
        ControlAction::Transfer {
            target: ControlTarget::Direct(target),
        } => target,
        action => panic!("expected a direct transfer, got {action:?}"),
    };
    assert_eq!(target.general_bank, GeneralRegisterBank::Primary);
    assert_eq!(target.float_bank, FloatBank::Unknown);
    assert_eq!(target.fpscr, None);
}

#[test]
fn predecrement_writes_the_base_and_memory_without_clobbering_registers() {
    let at = point(GeneralRegisterBank::Primary, FloatBank::Primary);
    let save = Sh4Pr0Sz0::semantics(
        &Instruction::MovLStorePreDec {
            rm: Register::R14,
            rn: Register::R15,
        },
        &at,
    )
    .unwrap();
    for reg in [
        Location::Pr,
        Location::General(at.general_register(Register::R14)),
        Location::FloatLane {
            bank: FloatLaneBank::Primary,
            index: 15,
        },
    ] {
        assert!(!save.may_write::<Sh4Pr0Sz0>(&reg));
    }
    assert!(save.may_write::<Sh4Pr0Sz0>(&Location::General(at.general_register(Register::R15))));
    assert!(
        save.may_write::<Sh4Pr0Sz0>(&Location::Memory(sh4::MemoryLocation {
            addressing: sh4::Addressing::Register(at.general_register(Register::R1)),
            byte_len: 4
        }))
    );
    assert!(save.may_write::<Sh4Pr0Sz0>(&Location::Mmucr));
}

#[test]
fn only_the_admitted_slot_supplies_the_destination_context() {
    use typed_isa_core::FlowGraph;
    let at = point(GeneralRegisterBank::Banked, FloatBank::Primary);
    let graph = |slot| {
        FlowGraph::<Sh4Pr0Sz0>::propagate_with_slots(
            &[
                (0x1000, Instruction::Bts { disp: 2 }),
                (0x1002, slot),
                (0x1004, Instruction::Nop),
                (0x1008, Instruction::Nop),
            ],
            at,
            |i, _| !i.is_illegal_delay_slot(),
        )
    };
    let flow = graph(Instruction::Frchg).unwrap();
    let nodes = flow.facts().instructions();
    assert_eq!(nodes[1].point.float_bank, FloatBank::Primary);
    for pc in [0x1004, 0x1008] {
        let dest = nodes.iter().find(|i| i.point.location == pc).unwrap();
        assert_eq!(
            dest.point,
            AnalysisPoint {
                location: pc,
                float_bank: FloatBank::Alternate,
                ..at
            }
        );
    }
    // Neither loss nor a change of the selected decode profile may be ignored.
    assert!(graph(Instruction::LdsFpscr { rm: Register::R2 }).is_err());
    assert!(graph(Instruction::Fschg).is_err());
}

#[test]
fn rte_delay_slot_uses_the_sr_context_restored_from_ssr() {
    let initial = point(GeneralRegisterBank::Primary, FloatBank::Primary);
    let slot = Sh4Pr0Sz0::semantics(&Instruction::Rte, &initial)
        .unwrap()
        .control_flow
        .delay_slot
        .unwrap()
        .point;

    assert_eq!(slot.general_bank, GeneralRegisterBank::Unknown);
    assert_eq!(slot.float_bank, FloatBank::Primary);
    assert_eq!(slot.fpscr, initial.fpscr);
}

#[test]
fn ftrv_reads_xmtrx_from_the_opposite_physical_float_bank() {
    let instruction = Instruction::Ftrv {
        fvn: VectorRegister::new(4).unwrap(),
    };
    let semantics = Sh4Pr0Sz0::semantics(
        &instruction,
        &point(GeneralRegisterBank::Primary, FloatBank::Primary),
    )
    .unwrap();

    for index in 0..16 {
        assert!(has_access(
            &semantics.location_accesses,
            Location::FloatLane {
                bank: FloatLaneBank::Extended,
                index,
            },
            AccessKind::Read,
        ));
    }
    for index in 4..8 {
        let lane = Location::FloatLane {
            bank: FloatLaneBank::Primary,
            index,
        };
        assert!(has_access(
            &semantics.location_accesses,
            lane,
            AccessKind::Read,
        ));
        assert!(has_access(
            &semantics.location_accesses,
            lane,
            AccessKind::Write,
        ));
    }
}

#[test]
fn privileged_boundaries_and_ldtlb_expose_their_architectural_state() {
    let initial = point(GeneralRegisterBank::Primary, FloatBank::Primary);
    let ldtlb = Sh4Pr0Sz0::semantics(&Instruction::Ldtlb, &initial).unwrap();
    for location in [
        Location::Pteh,
        Location::Ptel,
        Location::Ptea,
        Location::Mmucr,
    ] {
        assert!(has_access(
            &ldtlb.location_accesses,
            location,
            AccessKind::Read,
        ));
    }
    assert!(has_access(
        &ldtlb.location_accesses,
        Location::Tlb,
        AccessKind::Write,
    ));

    let trap = Sh4Pr0Sz0::semantics(&Instruction::Trapa { imm: 0x34 }, &initial).unwrap();
    for location in [Location::Ssr, Location::Spc, Location::Sgr] {
        assert!(has_access(
            &trap.location_accesses,
            location,
            AccessKind::Write,
        ));
    }
}

#[test]
fn trapa_saves_the_unbanked_sp_and_dispatches_without_a_table_read() {
    // Renesas SH-4 Software Manual §9.100. The immediate is saved in TRA.
    // Every handler starts at VBR + 0x100, independent of this immediate.
    use typed_isa_core::AccessKind::{Read, Write};
    fn check<P>()
    where
        P: sh4::Sh4Profile<CodeLocation = u32>
            + StaticSemantics<AnalysisPoint = AnalysisPoint, Location = Location>,
    {
        for bank in [
            GeneralRegisterBank::Primary,
            GeneralRegisterBank::Banked,
            GeneralRegisterBank::Unknown,
        ] {
            let at = AnalysisPoint::for_profile::<P>(0x1000, bank, FloatBank::Primary);
            for imm in 0..=255 {
                let op = P::decode_one(&[imm, 0xc3], &at.location).unwrap();
                let f = P::semantics(op.instruction(), &at).unwrap();
                let a = &f.location_accesses;
                let sp = Location::General(GeneralRegisterLocation::Primary(Register::R15));
                assert!(has_access(a, sp, Read));
                assert!(!has_access(a, sp, Write));
                assert!(has_access(a, Location::Vbr, Read));
                for l in [
                    Location::Tra,
                    Location::Ssr,
                    Location::Spc,
                    Location::Sgr,
                    Location::Expevt,
                ] {
                    assert!(has_access(a, l, Write));
                }
                assert!(!a.iter().any(|x| matches!(x.location, Location::Memory(_))));
            }
        }
    }
    check::<Sh4Pr0Sz0>();
    check::<sh4::Sh4Pr0Sz1>();
    check::<sh4::Sh4Pr1Sz0>();
    check::<sh4::Sh4Pr1Sz1>();
}

#[test]
fn source_analysis_propagates_the_missing_fpscr_state() {
    use typed_isa_core::SourceSemanticsError;
    let mut at = point(GeneralRegisterBank::Primary, FloatBank::Primary);
    at.fpscr = None;
    assert!(matches!(
        Sh4Pr0Sz0::decode_with_semantics(&[0x09, 0x00], &at),
        Err(SourceSemanticsError::Semantics(
            SemanticError::UnavailableDecodeState
        ))
    ));
}
