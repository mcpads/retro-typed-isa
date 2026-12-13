use checked_trampoline::{Error, Hook, Plan, relocate};
use typed_isa_core::{FlowError, FlowGraph, StaticSemantics};
use v30::{
    AnalysisPoint, CodeLocation, Instruction::*, InterruptState, Location, Operand::*, Register16,
    V30,
};
use w65c816 as w;

fn point(off: u16) -> AnalysisPoint {
    AnalysisPoint::new(CodeLocation { seg: 0x1000, off }, InterruptState::Enabled)
}
fn hook(payload: &[v30::Instruction]) -> Hook<'_, V30> {
    Hook {
        entry: point(0),
        trampoline: point(0x20),
        original: &[0xb8, 3, 0, 0x90],
        free: &[0xff; 32],
        payload,
        stack_budget: 4,
        outputs: &[],
        entries: &[],
        retained: &[],
    }
}
fn check<'a>(h: &Hook<'a, V30>) -> Result<Plan<'a, V30>, Error> {
    h.check(|a| a.linear() & 0xfffff, |_| None)
}

#[test]
fn restores_live_bx_and_replays_ax_after_payload() {
    let code = [
        Push {
            src: Reg16(Register16::BX),
        },
        Mov {
            dest: Reg16(Register16::BX),
            src: Imm16(1),
        },
        Mov {
            dest: Reg16(Register16::AX),
            src: Imm16(2),
        },
        Pop {
            dest: Reg16(Register16::BX),
        },
    ];
    let mut h = hook(&code);
    let p = check(&h).unwrap();
    assert_eq!(p.stack_peak, 4);
    assert_eq!(p.resume, point(4));
    assert_eq!(p.site.bytes(), [0xe8, 0x1d, 0, 0x90]);
    assert_eq!(
        p.body.bytes(),
        [0x53, 0xbb, 1, 0, 0xb8, 2, 0, 0x5b, 0xb8, 3, 0, 0x90, 0xc3]
    );
    assert_eq!(p.displaced_free, [0xff; 13]);
    h.stack_budget = 3;
    assert!(matches!(check(&h), Err(Error::Budget(4))));
    assert!(matches!(check(&hook(&code[1..3])), Err(Error::Live(0, _))));
    assert!(matches!(check(&hook(&code[..3])), Err(Error::Stack(3))));
    assert!(matches!(
        check(&hook(&[
            code[0].clone(),
            Pop {
                dest: Reg16(Register16::AX)
            }
        ])),
        Err(Error::Stack(1))
    ));
}

#[test]
fn rejects_overlap_resume_mirrors_and_retained_entries() {
    let mut h = hook(&[]);
    h.trampoline = point(4);
    assert!(matches!(check(&h), Err(Error::Overlap)));
    h.trampoline = point(32);
    assert!(matches!(
        h.check(|a| a.off % 32, |_| None),
        Err(Error::Overlap)
    ));
    for off in [1, 32, 36] {
        let entries = [point(off)];
        assert!(matches!(
            check(&Hook {
                entries: &entries,
                ..hook(&[])
            }),
            Err(Error::Overlap)
        ));
        let branch = Jcc {
            cond: v30::Condition::Ne,
            target: (off as i8) - 66,
        };
        let facts = V30::analyze_sequence([(point(64), &branch)]).unwrap();
        assert!(matches!(
            check(&Hook {
                retained: &[&facts],
                ..hook(&[])
            }),
            Err(Error::Incoming(_))
        ));
    }
    h.trampoline.location.seg += 1;
    assert!(matches!(check(&h), Err(Error::Placement)));
}

#[test]
fn rejects_partial_or_stack_dependent_replay_and_small_cave() {
    for original in [
        &[0x90, 0x90, 0xb8][..],
        &[0x50, 0x90, 0x90],
        &[0x89, 0xe0, 0x90],
        &[0xe8, 0, 0],
    ] {
        assert!(
            check(&Hook {
                original,
                ..hook(&[])
            })
            .is_err()
        );
    }
    assert!(matches!(
        check(&Hook {
            free: &[0; 4],
            ..hook(&[])
        }),
        Err(Error::Capacity)
    ));
}

#[test]
fn loop_fixed_point_keeps_partial_reads_and_full_kills_distinct() {
    let code = [
        (point(0).location, Nop),
        (
            point(1).location,
            Jcc {
                cond: v30::Condition::Ne,
                target: -3,
            },
        ),
        (
            point(3).location,
            Mov {
                dest: Reg16(Register16::AX),
                src: Reg16(Register16::BX),
            },
        ),
        (point(9).location, Nop),
    ];
    let g = FlowGraph::<V30>::propagate(&code, point(0)).unwrap();
    assert_eq!(g.predecessors(0), Some(&[1][..]));
    assert_eq!(
        g.live_in(&Location::Register16(Register16::AX), |_| true),
        [false; 3]
    );
    assert_eq!(
        g.live_in(&Location::Register8(v30::Register8::BH), |_| false),
        [true; 3]
    );
    let partial = Mov {
        dest: Reg8(v30::Register8::AL),
        src: Imm8(1),
    };
    let g = FlowGraph::<V30>::propagate(&[(point(0).location, partial)], point(0)).unwrap();
    assert!(g.live_in(&Location::Register16(Register16::AX), |_| true)[0]);
}

fn native(bank: u8, pc: u16) -> w::AnalysisPoint {
    w::AnalysisPoint::new(w::CodeLocation::new(bank, pc), w::CpuMode::NATIVE_M8_X16)
}

#[test]
fn long_hook_tracks_index_width_and_pull_flags() {
    use w::{AddressingMode::Implied, Instruction, Mnemonic::*, Operand};
    let implied = |m| Instruction::new(m, Implied, Operand::None);
    let payload = [implied(Phx), implied(Inx), implied(Plx)];
    let mut h = Hook::<w::W65C816M8X16> {
        entry: native(0x80, 0x1000),
        trampoline: native(0x81, 0x8000),
        original: &[0xa9, 1, 0xea, 0xea],
        free: &[0; 16],
        payload: &payload,
        stack_budget: 5,
        outputs: &[],
        entries: &[],
        retained: &[],
    };
    let p = h.check(|a| *a, |_| None).unwrap();
    assert_eq!(p.stack_peak, 5);
    assert_eq!(p.site.bytes(), [0x22, 0, 0x80, 0x81]);
    assert_eq!(
        p.body.bytes(),
        [0xda, 0xe8, 0xfa, 0xa9, 1, 0xea, 0xea, 0x6b]
    );
    h.original = &[0xea; 4];
    let pulls = [implied(Phx), implied(Plx)];
    h.payload = &pulls;
    assert!(matches!(h.check(|a| *a, |_| None), Err(Error::Live(1, _))));
}

#[test]
fn propagates_native_width_and_refuses_incompatible_join() {
    use w::{AddressingMode as A, Instruction as I, Mnemonic::*, Operand as O};
    let loc = |n| native(0x80, n).location();
    let mut code = [
        (loc(0), I::new(Bne, A::Relative8, O::Relative8(2))),
        (loc(2), I::new(Rep, A::ImmediateByte, O::Byte(0x20))),
        (loc(4), I::new(Nop, A::Implied, O::None)),
    ];
    let propagate = |slice: &[_], pc| {
        FlowGraph::<w::W65C816M8X16>::propagate_with(slice, native(0x80, pc), |i, p| {
            w::semantics_at(
                i,
                p.location(),
                p.mode().ok_or(w::SemanticError::UnknownMode)?,
            )
        })
    };
    assert!(matches!(
        propagate(&code, 0),
        Err(FlowError::ConflictingEntry(2))
    ));
    code[2].1 = I::new(Lda, A::Immediate, O::Word(0x1234));
    let g = propagate(&code, 2).unwrap();
    assert_eq!(
        g.facts().instructions()[1].point.mode(),
        Some(w::CpuMode::NATIVE_M16_X16)
    );
}

#[test]
fn preserves_aligned_literal_and_rejects_unencodable_distance() {
    use sh2::{Instruction::*, Register, Sh2};
    let i = MovLPcRel {
        rn: Register::R1,
        disp: 8,
    };
    let moved = relocate::<Sh2>(&i, &0x1002, &0x1006).unwrap();
    assert_eq!(
        moved.instruction,
        MovLPcRel {
            rn: Register::R1,
            disp: 7
        }
    );
    assert!(relocate::<Sh2>(&i, &0x1002, &0x1100).is_err());
}

#[test]
fn refuses_delayed_call_and_keeps_opaque_exits_live() {
    use psx_r3000a::{Instruction as I, PsxR3000A as Cpu};
    let i = I::Jal { target: 0x200 };
    assert!(relocate::<Cpu>(&i, &0x100, &0x140).is_err());
    assert!(relocate::<Cpu>(&I::nop(), &0x100, &0x140).is_ok());
    let g = FlowGraph::<Cpu>::propagate(&[(0x100, i), (0x104, I::nop())], 0x100).unwrap();
    assert_eq!(g.opaque_exits().collect::<Vec<_>>(), [0]);
    assert_eq!(g.facts().instructions().len(), 1);
    let link = &g.facts().instructions()[0].semantics.location_accesses[0].location;
    assert!(g.live_in(link, |_| false)[0]);
}

#[test]
fn both_branch_paths_must_overwrite_before_read() {
    let code = [
        (
            point(0).location,
            Jcc {
                cond: v30::Condition::Ne,
                target: 3,
            },
        ),
        (
            point(2).location,
            Mov {
                dest: Reg16(Register16::AX),
                src: Imm16(3),
            },
        ),
        (
            point(5).location,
            Mov {
                dest: Reg16(Register16::CX),
                src: Reg16(Register16::AX),
            },
        ),
    ];
    let graph = FlowGraph::<V30>::propagate(&code, point(0)).unwrap();
    assert_eq!(
        graph.live_in(&Location::Register16(Register16::AX), |_| false),
        [true, false, true]
    );
    assert_eq!(graph.predecessors(2), Some(&[0, 1][..]));
    assert!(matches!(
        FlowGraph::<V30>::propagate(&code, point(1)),
        Err(FlowError::MissingEntry)
    ));
    assert!(matches!(
        FlowGraph::<V30>::propagate(&[code[0].clone(), code[0].clone()], point(0)),
        Err(FlowError::DuplicateLocation)
    ));
}

#[test]
fn code_references_and_unresolved_mappings_block_the_body() {
    let instruction = OutAl {
        port: v30::PortAddress::Imm8(1),
    };
    let facts = V30::analyze_sequence([(point(64), &instruction)]).unwrap();
    let inventories = [&facts];
    let h = Hook {
        retained: &inventories,
        ..hook(&[])
    };
    assert!(matches!(check(&h), Err(Error::Overlap)));
    assert!(matches!(
        h.check(
            |a| *a,
            |_| Some(vec![point(31).location, point(32).location])
        ),
        Err(Error::Overlap)
    ));
    assert!(h.check(|a| *a, |_| Some(vec![])).is_ok());
}

#[test]
fn writing_a_hook_uses_its_own_code_locations_and_profile_even_for_identical_offsets() {
    use checked_trampoline::Options;
    use expected_write::{ImageRegion, RegionKind, WriteIntent, WritePlan};
    let layout = || {
        WritePlan::new().region(ImageRegion {
            id: "code".into(),
            range: 0..48,
            kind: RegionKind::MachineCode,
            reason: "synthetic segmented code".into(),
        })
    };
    let v = hook(&[]);
    let pair = v
        .prepare_writes(
            &Options::default(),
            |p| p.linear(),
            |_| None,
            |p| Some(usize::from(p.off)),
            "near",
        )
        .unwrap();
    let mut input = [0xff; 48];
    input[..4].copy_from_slice(v.original);
    let output = pair.apply(&input, layout()).unwrap();
    assert_eq!(&output[..4], &[0xe8, 29, 0, 0x90]);
    pair.audit(&input, &output, layout()).unwrap();

    let h = Hook::<w::W65C816M8X16> {
        entry: native(0x80, 0x1000),
        trampoline: native(0x81, 0x8000),
        original: &[0xa9, 1, 0xea, 0xea],
        free: &[0xff; 16],
        payload: &[],
        entries: &[],
        retained: &[],
        outputs: &[],
        stack_budget: 3,
    };
    let mapped = |p: &w::CodeLocation| match p.bank() {
        0x80 => Some(usize::from(p.program_counter().checked_sub(0x1000)?)),
        0x81 => Some(32 + usize::from(p.program_counter().checked_sub(0x8000)?)),
        _ => None,
    };
    let pair = h
        .prepare_writes(
            &Options::default(),
            |p| p.to_u32(),
            |_| None,
            mapped,
            "long",
        )
        .unwrap();
    input[..4].copy_from_slice(h.original);
    let output = pair.apply(&input, layout()).unwrap();
    assert_eq!(&output[..4], &[0x22, 0, 0x80, 0x81]);
    assert_eq!(&output[32..37], &[0xa9, 1, 0xea, 0xea, 0x6b]);
    pair.audit(&input, &output, layout()).unwrap();
    let mut altered = pair.add_to(layout());
    let WriteIntent::MachineCode(ref mut provenance) = altered.writes[0].intent else {
        panic!()
    };
    provenance.isa_profile_id = "w65c816-m16-x16".into();
    assert!(altered.apply(&input, Some(&pair)).is_err());
}
