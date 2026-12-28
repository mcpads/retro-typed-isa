//! Semantic facts transcribed independently from the IDT R30xx software
//! reference and Sony Inline Programming Reference release 4.3.

use std::collections::BTreeSet;

use psx_r3000a::{
    Cop0StatusField, GteCommand, GteDataRegister, GteOpcode, IndirectTarget, Instruction, Location,
    PsxR3000A, Register,
};
use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, ControlTarget, DelaySlotExecution, StaticSemantics,
};

const PC: u32 = 0x8001_0000;

fn data_accesses(instruction: &Instruction, kind: AccessKind) -> BTreeSet<u8> {
    PsxR3000A::semantics(instruction, &PC)
        .unwrap()
        .location_accesses
        .into_iter()
        .filter_map(|access| match (access.kind, access.location) {
            (actual, Location::GteData(register)) if actual == kind => Some(register.index()),
            _ => None,
        })
        .collect()
}

// PSX-SPX, GTE Command Encoding and the MVMVA equation. Translation
// selector 2 can still affect FLAG even though the final MAC sum drops
// the first term. The last matrix uses red, IR0, RT13 and RT22.
fn mvmva_inputs(matrix: u8, vector: u8, translation: u8) -> (u32, u32) {
    let mut data = [0b11, 0b11 << 2, 0b11 << 4, 0b111 << 9][vector as usize];
    let mut control = if matrix == 3 {
        data |= (1 << 6) | (1 << 8);
        (1 << 1) | (1 << 2)
    } else {
        0b11111 << (8 * matrix)
    };
    if translation < 3 {
        control |= 0b111 << (5 + 8 * translation);
    }
    (data, control)
}

fn mask(registers: &[u8]) -> u32 {
    registers.iter().fold(0, |bits, i| bits | (1 << i))
}

fn command_ports(cmd: GteCommand) -> [u32; 4] {
    let mut ports = [0; 4];
    let facts = PsxR3000A::semantics(&Instruction::Gte(cmd), &PC).unwrap();
    for a in facts.location_accesses {
        assert_eq!(a.occurrence, AccessOccurrence::Always, "{cmd:?}");
        let (bank, index) = match a.location {
            Location::GteData(d) => (0, d.index()),
            Location::GteControl(c) => (1, c.index()),
            other => panic!("unexpected {other:?} in {cmd:?}"),
        };
        let slot = bank + 2 * usize::from(a.kind == AccessKind::Write);
        ports[slot] |= 1 << index;
    }
    ports
}

#[test]
fn every_sony_gte_command_has_its_calculation_inputs_outputs_and_flag() {
    struct Row {
        opcode: GteOpcode,
        data_reads: &'static [u8],
        data_writes: &'static [u8],
        control_reads: &'static [u8],
    }

    const COLOR_OUT: &[u8] = &[9, 10, 11, 20, 21, 22, 25, 26, 27];
    const LIGHT_CONTROL: &[u8] = &[8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20];
    const DEPTH_CONTROL: &[u8] = &[21, 22, 23];
    const ROWS: &[Row] = &[
        Row {
            opcode: GteOpcode::Rtps,
            data_reads: &[0, 1, 13, 14, 17, 18, 19],
            data_writes: &[8, 9, 10, 11, 12, 13, 14, 16, 17, 18, 19, 24, 25, 26, 27],
            control_reads: &[0, 1, 2, 3, 4, 5, 6, 7, 24, 25, 26, 27, 28],
        },
        Row {
            opcode: GteOpcode::Rtpt,
            data_reads: &[0, 1, 2, 3, 4, 5, 19],
            data_writes: &[8, 9, 10, 11, 12, 13, 14, 16, 17, 18, 19, 24, 25, 26, 27],
            control_reads: &[0, 1, 2, 3, 4, 5, 6, 7, 24, 25, 26, 27, 28],
        },
        Row {
            opcode: GteOpcode::Ncds,
            data_reads: &[0, 1, 6, 8, 21, 22],
            data_writes: COLOR_OUT,
            control_reads: &[8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23],
        },
        Row {
            opcode: GteOpcode::Ncdt,
            data_reads: &[0, 1, 2, 3, 4, 5, 6, 8],
            data_writes: COLOR_OUT,
            control_reads: &[8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23],
        },
        Row {
            opcode: GteOpcode::Nccs,
            data_reads: &[0, 1, 6, 21, 22],
            data_writes: COLOR_OUT,
            control_reads: LIGHT_CONTROL,
        },
        Row {
            opcode: GteOpcode::Ncct,
            data_reads: &[0, 1, 2, 3, 4, 5, 6],
            data_writes: COLOR_OUT,
            control_reads: LIGHT_CONTROL,
        },
        Row {
            opcode: GteOpcode::Cdp,
            data_reads: &[6, 8, 9, 10, 11, 21, 22],
            data_writes: COLOR_OUT,
            control_reads: &[13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23],
        },
        Row {
            opcode: GteOpcode::Cc,
            data_reads: &[6, 9, 10, 11, 21, 22],
            data_writes: COLOR_OUT,
            control_reads: &[13, 14, 15, 16, 17, 18, 19, 20],
        },
        Row {
            opcode: GteOpcode::Ncs,
            data_reads: &[0, 1, 6, 21, 22],
            data_writes: COLOR_OUT,
            control_reads: LIGHT_CONTROL,
        },
        Row {
            opcode: GteOpcode::Nct,
            data_reads: &[0, 1, 2, 3, 4, 5, 6],
            data_writes: COLOR_OUT,
            control_reads: LIGHT_CONTROL,
        },
        Row {
            opcode: GteOpcode::Mvmva,
            data_reads: &[0, 1],
            data_writes: &[9, 10, 11, 25, 26, 27],
            control_reads: &[0, 1, 2, 3, 4, 5, 6, 7],
        },
        Row {
            opcode: GteOpcode::Intpl,
            data_reads: &[6, 8, 9, 10, 11, 21, 22],
            data_writes: COLOR_OUT,
            control_reads: DEPTH_CONTROL,
        },
        Row {
            opcode: GteOpcode::Dcpl,
            data_reads: &[6, 8, 9, 10, 11, 21, 22],
            data_writes: COLOR_OUT,
            control_reads: DEPTH_CONTROL,
        },
        Row {
            opcode: GteOpcode::Dpcs,
            data_reads: &[6, 8, 21, 22],
            data_writes: COLOR_OUT,
            control_reads: DEPTH_CONTROL,
        },
        Row {
            opcode: GteOpcode::Dpct,
            data_reads: &[6, 8, 20, 21, 22],
            data_writes: COLOR_OUT,
            control_reads: DEPTH_CONTROL,
        },
        Row {
            opcode: GteOpcode::Sqr,
            data_reads: &[9, 10, 11],
            data_writes: &[9, 10, 11, 25, 26, 27],
            control_reads: &[],
        },
        Row {
            opcode: GteOpcode::Avsz3,
            data_reads: &[17, 18, 19],
            data_writes: &[7, 24],
            control_reads: &[29],
        },
        Row {
            opcode: GteOpcode::Avsz4,
            data_reads: &[16, 17, 18, 19],
            data_writes: &[7, 24],
            control_reads: &[30],
        },
        Row {
            opcode: GteOpcode::Nclip,
            data_reads: &[12, 13, 14],
            data_writes: &[24],
            control_reads: &[],
        },
        Row {
            opcode: GteOpcode::Op,
            data_reads: &[9, 10, 11],
            data_writes: &[9, 10, 11, 25, 26, 27],
            control_reads: &[0, 2, 4],
        },
        Row {
            opcode: GteOpcode::Gpf,
            data_reads: &[6, 8, 9, 10, 11, 21, 22],
            data_writes: COLOR_OUT,
            control_reads: &[],
        },
        Row {
            opcode: GteOpcode::Gpl,
            data_reads: &[6, 8, 9, 10, 11, 21, 22, 25, 26, 27],
            data_writes: COLOR_OUT,
            control_reads: &[],
        },
    ];

    assert_eq!(ROWS.len(), GteOpcode::ALL.len());
    assert_eq!(
        ROWS.iter().map(|row| row.opcode).collect::<BTreeSet<_>>(),
        GteOpcode::ALL.into_iter().collect()
    );
    // The five fake opcode bits are ignored. Only MVMVA uses the
    // matrix/vector selectors. sf and lm change results, never the ports.
    for row in ROWS {
        let default = (mask(row.data_reads), mask(row.control_reads));
        if row.opcode == GteOpcode::Mvmva {
            assert_eq!(default, mvmva_inputs(0, 0, 0));
        }
        for selectors in 0u8..64 {
            let matrix = selectors / 16;
            let vector = selectors / 4 % 4;
            let control_vector = selectors % 4;
            let (data, control) = if row.opcode == GteOpcode::Mvmva {
                mvmva_inputs(matrix, vector, control_vector)
            } else {
                default
            };
            let expected = [data, control, mask(row.data_writes), 1 << 31];
            for modifiers in 0u8..128 {
                let cmd = GteCommand {
                    opcode: row.opcode,
                    matrix,
                    vector,
                    control_vector,
                    fake: modifiers / 4,
                    shift_fraction: modifiers & 2 != 0,
                    limit_unsigned: modifiers & 1 != 0,
                };
                assert_eq!(command_ports(cmd), expected, "{cmd:?}");
            }
        }
    }
}

#[test]
fn r3000_control_rules_do_not_import_abi_return_conventions() {
    let jump = PsxR3000A::semantics(&Instruction::Jr { rs: Register::RA }, &PC).unwrap();
    assert_eq!(
        jump.control_flow.action,
        ControlAction::Transfer {
            target: ControlTarget::Indirect(IndirectTarget::Register(Register::RA))
        }
    );
    assert_eq!(
        jump.control_flow.delay_slot.unwrap().execution,
        DelaySlotExecution::Always
    );

    let rfe = PsxR3000A::semantics(&Instruction::Rfe, &PC).unwrap();
    assert_eq!(rfe.control_flow.action, ControlAction::Continue);
    assert!(rfe.location_accesses.iter().any(|access| access.location
        == Location::Cop0Status(Cop0StatusField::ModeStack)
        && access.kind == AccessKind::Read));
}

#[test]
fn discarded_jalr_links_never_create_return_site_edges() {
    use typed_isa_core::EdgeKind;
    // JR $t0 and JALR $zero,$t0 have the same control effects but different bytes.
    for (word, link) in [
        (0x0100_0008, None),
        (0x0100_0009, None),
        (0x0100_f809, Some(Register::RA)),
        (0x0100_4809, Some(Register::T1)),
    ] {
        let op = psx_r3000a::decode_word(word, PC).unwrap();
        assert_eq!(psx_r3000a::encode_word(&op, PC).unwrap(), word);
        assert_eq!(op.written_gpr(), link);
        let seq = PsxR3000A::analyze_sequence([(PC, &op)]).unwrap();
        let flow = &seq.instructions()[0].semantics.control_flow;
        assert_eq!(
            flow.delay_slot.as_ref().unwrap().execution,
            DelaySlotExecution::Always
        );
        assert_eq!(flow.fallthrough, None);
        let target = ControlTarget::Indirect(IndirectTarget::Register(Register::T0));
        assert_eq!(
            flow.action,
            if link.is_some() {
                ControlAction::LinkedTransfer {
                    target,
                    return_site: PC + 8,
                }
            } else {
                ControlAction::Transfer { target }
            }
        );
        assert_eq!(
            seq.edges().iter().any(|e| e.kind == EdgeKind::ReturnSite),
            link.is_some()
        );
    }
}

#[test]
fn merge_load_reads_and_updates_its_destination() {
    let merge = PsxR3000A::semantics(
        &Instruction::Lwl {
            rt: Register::T0,
            base: Register::T1,
            offset: 1,
        },
        &PC,
    )
    .unwrap();
    assert!(
        merge
            .location_accesses
            .iter()
            .any(|access| access.location == Location::Gpr(Register::T0)
                && access.kind == AccessKind::Read)
    );
    assert!(
        merge
            .location_accesses
            .iter()
            .any(|access| access.location == Location::Gpr(Register::T0)
                && access.kind == AccessKind::Write)
    );
}

#[test]
fn sign_branch_always_links_even_when_control_falls_through() {
    // IDT R30xx Table 2.6b and PSX-SPX CPU Specifications, Branch opcodes.
    // The comparison can read the old $ra. The slot sees the new one.
    for word in [0x0510_0002, 0x0511_0002, 0x07f0_0002, 0x07f1_0002] {
        let op = psx_r3000a::decode_word(word, PC).unwrap();
        let facts = PsxR3000A::semantics(&op, &PC).unwrap();
        let flow = facts.control_flow;
        assert_eq!(
            flow.action,
            ControlAction::LinkedTransfer {
                target: ControlTarget::Direct(PC + 12),
                return_site: PC + 8,
            }
        );
        assert_eq!(flow.fallthrough, Some(PC + 8));
        assert_eq!(
            flow.delay_slot.unwrap().execution,
            DelaySlotExecution::Always
        );
        let rs = if word >> 24 == 7 {
            Register::RA
        } else {
            Register::T0
        };
        assert!(
            facts
                .location_accesses
                .iter()
                .any(|a| a.kind == AccessKind::Read && a.location == Location::Gpr(rs))
        );
        let writes = facts
            .location_accesses
            .iter()
            .filter(|a| a.kind == AccessKind::Write)
            .map(|a| (a.location, a.occurrence))
            .collect::<Vec<_>>();
        assert_eq!(
            writes,
            [(Location::Gpr(Register::RA), AccessOccurrence::Always)]
        );
    }
}

#[test]
fn gte_transfer_ports_expand_their_documented_implicit_effects() {
    let sxyp = PsxR3000A::semantics(
        &Instruction::Mtc2 {
            rt: Register::T0,
            rd: 15,
        },
        &PC,
    )
    .unwrap();
    for index in [12, 13, 14] {
        assert!(
            sxyp.location_accesses
                .iter()
                .any(|access| access.kind == AccessKind::Write
                    && access.location == Location::GteData(GteDataRegister::new(index).unwrap()))
        );
    }

    let irgb = PsxR3000A::semantics(
        &Instruction::Mtc2 {
            rt: Register::T0,
            rd: 28,
        },
        &PC,
    )
    .unwrap();
    for index in [9, 10, 11] {
        assert!(
            irgb.location_accesses
                .iter()
                .any(|access| access.kind == AccessKind::Write
                    && access.location == Location::GteData(GteDataRegister::new(index).unwrap()))
        );
    }
}
#[test]
fn cop2_transfers_report_backing_registers_for_mirrors_fifos_and_read_only_ports() {
    // PSX-SPX, GTE data registers. CPU and memory transfers share the same ports.
    let rt = Register::T0;
    let base = Register::A0;
    let offset = 0;
    for rd in 0..32 {
        let sources = match rd {
            15 => vec![14],
            28 | 29 => vec![9, 10, 11],
            _ => vec![rd],
        };
        for i in [
            Instruction::Mfc2 { rt, rd },
            Instruction::Swc2 {
                rt: rd,
                base,
                offset,
            },
        ] {
            assert_eq!(
                data_accesses(&i, AccessKind::Read),
                sources.iter().copied().collect(),
                "{i:?}"
            );
            assert!(data_accesses(&i, AccessKind::Write).is_empty());
        }
        let outputs = match rd {
            15 => vec![12, 13, 14],
            28 => vec![9, 10, 11],
            29 | 31 => vec![],
            30 => vec![30, 31],
            _ => vec![rd],
        };
        for i in [
            Instruction::Mtc2 { rt, rd },
            Instruction::Lwc2 {
                rt: rd,
                base,
                offset,
            },
        ] {
            let inputs = if rd == 15 {
                BTreeSet::from([13, 14])
            } else {
                BTreeSet::new()
            };
            assert_eq!(data_accesses(&i, AccessKind::Read), inputs, "{i:?}");
            assert_eq!(
                data_accesses(&i, AccessKind::Write),
                outputs.iter().copied().collect(),
                "{i:?}"
            );
            // Ignoring a write to a read-only port must not drop the transfer source.
            assert!(
                PsxR3000A::semantics(&i, &PC)
                    .unwrap()
                    .location_accesses
                    .iter()
                    .any(|a| a.kind == AccessKind::Read
                        && matches!(
                            a.location,
                            Location::Gpr(Register::T0) | Location::Memory(_)
                        ))
            );
        }
    }
}

// IDT R30xx Appendix A, MTHI and MTLO. PSX-SPX also documents the
// partial companion value when a move cancels an unfinished product.
#[test]
fn writing_one_product_register_can_invalidate_the_other() {
    use AccessOccurrence::{Always, Conditional};
    use Location::{Hi, Lo};
    for (ins, hi, lo) in [
        (Instruction::Mthi { rs: Register::T0 }, Always, Conditional),
        (Instruction::Mtlo { rs: Register::T0 }, Conditional, Always),
    ] {
        let f = PsxR3000A::semantics(&ins, &PC).unwrap();
        for (r, occurrence) in [(Hi, hi), (Lo, lo)] {
            let writes: Vec<_> = f
                .location_accesses
                .iter()
                .filter(|a| a.kind == AccessKind::Write && a.location == r)
                .map(|a| a.occurrence)
                .collect();
            assert_eq!(writes, [occurrence], "{ins:?} {r:?}");
            assert!(!f.may_read::<PsxR3000A>(&r));
        }
    }
}
