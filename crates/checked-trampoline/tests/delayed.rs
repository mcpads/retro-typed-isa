//! Expected branch distances use Hitachi SH-1/SH-2 Programming Manual
//! BRA/BSR/RTS and IDT R30xx Software Reference Manual J/JAL/JR.
use checked_trampoline::{Error, Hook, LinkMode, Memory, Options};
use psx_r3000a::{Instruction as P, Location as PL, PsxR3000A, Register as R};
use sh2::{Instruction as H, Location as HL, Register as G, Sh2};
use typed_isa_core::{StaticSemantics, TypedIsa};

fn sh() -> Hook<'static, Sh2> {
    Hook {
        entry: 0x1000,
        trampoline: 0x1100,
        original: &[0xe1, 7, 0, 9, 0, 9, 0, 9],
        free: &[0; 32],
        payload: &[H::MovImm { rn: G::R1, imm: 5 }],
        outputs: &[],
        stack_budget: 0,
        entries: &[],
        retained: &[],
    }
}
fn psx() -> Hook<'static, PsxR3000A> {
    Hook {
        entry: 0x8001_0000,
        trampoline: 0x8001_0100,
        original: &[0; 16],
        free: &[0; 64],
        payload: &[],
        outputs: &[],
        stack_budget: 0,
        entries: &[],
        retained: &[],
    }
}
fn map(p: &u32) -> u32 {
    p & 0x1fff_ffff
}

#[test]
fn paired_branches_preserve_existing_link_and_fill_whole_instructions() {
    let a = sh().check(map, |_| None).unwrap();
    assert_eq!(a.site.bytes(), [0xa0, 0x7e, 0, 9, 0, 9, 0, 9]);
    assert_eq!(
        a.body.bytes(),
        [0xe1, 5, 0xe1, 7, 0, 9, 0, 9, 0, 9, 0xaf, 0x7b, 0, 9]
    );
    assert_eq!(a.continuation, 2);
    assert_eq!(a.resume, 0x1008);
    assert_eq!(a.stack_peak, 0);
    let b = psx().check(map, |_| None).unwrap();
    assert_eq!(
        b.site.instructions(),
        &[
            P::J {
                target: 0x8001_0100
            },
            P::nop(),
            P::nop(),
            P::nop()
        ]
    );
    assert_eq!(
        &b.body.instructions()[4..],
        &[
            P::J {
                target: 0x8001_0008
            },
            P::nop()
        ]
    );
    assert_eq!(b.resume, 0x8001_0010);
}

#[test]
fn saved_link_uses_a_quarantined_scratch_and_restores_after_return_slot() {
    let r = HL::Register(G::R3);
    let opts = Options {
        link: LinkMode::SaveIn(&r),
        ..Options::default()
    };
    assert!(matches!(
        sh().check_with(&opts, map, |_| None),
        Err(Error::Link)
    ));
    let mut h = Hook {
        outputs: &[r],
        ..sh()
    };
    let a = h.check_with(&opts, map, |_| None).unwrap();
    assert_eq!(a.site.bytes(), [0x03, 0x2a, 0xb0, 0x7d, 0, 9, 0x43, 0x2a]);
    assert_eq!(a.continuation, 3);
    assert_eq!(&a.body.bytes()[10..], &[0, 0xb, 0, 9]);
    h.payload = &[H::MovReg {
        rm: G::R3,
        rn: G::R1,
    }];
    assert!(matches!(
        h.check_with(&opts, map, |_| None),
        Err(Error::Link)
    ));
    h.payload = &[];
    h.original = &[0xe3, 1, 0, 9, 0, 9, 0, 9];
    assert!(matches!(
        h.check_with(&opts, map, |_| None),
        Err(Error::Link)
    ));

    let tmp = PL::Gpr(R::T0);
    let h = Hook {
        outputs: &[tmp],
        ..psx()
    };
    let a = h
        .check_with(
            &Options {
                link: LinkMode::SaveIn(&tmp),
                ..Options::default()
            },
            map,
            |_| None,
        )
        .unwrap();
    assert_eq!(
        a.site.instructions(),
        &[
            P::Addu {
                rd: R::T0,
                rs: R::RA,
                rt: R::ZERO
            },
            P::Jal {
                target: h.trampoline
            },
            P::nop(),
            P::Addu {
                rd: R::RA,
                rs: R::T0,
                rt: R::ZERO
            }
        ]
    );
    assert_eq!(
        &a.body.instructions()[4..],
        &[P::Jr { rs: R::RA }, P::nop()]
    );
}

#[test]
fn a_link_output_does_not_authorize_replay_to_consume_the_changed_link() {
    let options = Options {
        link: LinkMode::Clobber,
        ..Options::default()
    };
    assert!(matches!(
        psx().check_with(&options, map, |_| None),
        Err(Error::Link)
    ));
    let mut h = Hook {
        outputs: &[PL::Gpr(R::RA)],
        ..psx()
    };
    let a = h.check_with(&options, map, |_| None).unwrap();
    assert_eq!(
        a.site.instructions()[0],
        P::Jal {
            target: h.trampoline
        }
    );
    assert_eq!(a.body.instructions()[4], P::Jr { rs: R::RA });
    h.original = &[0x21, 0x40, 0xe0, 0x03, 0, 0, 0, 0]; // addu t0,ra,zero
    assert!(matches!(
        h.check_with(&options, map, |_| None),
        Err(Error::Link)
    ));
    h.original = &[0; 8];
    let r = PL::Gpr(R::RA);
    assert!(matches!(
        h.check_with(
            &Options {
                link: LinkMode::SaveIn(&r),
                ..Options::default()
            },
            map,
            |_| None
        ),
        Err(Error::Link)
    ));
}

#[test]
fn rejects_out_of_reach_calls_wrong_regions_missing_slots_and_mirrors() {
    for (addr, len) in [
        (0x3000, 8),
        (0x1101, 8),
        (0x1100, 2),
        (0x1100, 5),
        (0x1008, 8),
    ] {
        let h = Hook {
            trampoline: addr,
            original: &sh().original[..len],
            ..sh()
        };
        assert!(h.check(map, |_| None).is_err());
    }
    for addr in [0xa001_0100, 0x8001_0102, 0x8001_0004, 0xffff_fffc] {
        assert!(
            Hook {
                trampoline: addr,
                ..psx()
            }
            .check(map, |_| None)
            .is_err()
        );
    }
    let h = Hook {
        entries: &[0xa001_0004],
        ..psx()
    };
    assert!(matches!(h.check(map, |_| None), Err(Error::Overlap)));
    assert!(
        Hook {
            original: &[0; 4],
            ..psx()
        }
        .check(map, |_| None)
        .is_err()
    );
}

#[test]
fn a_preceding_load_or_branch_cannot_be_interrupted_by_the_hook() {
    let h = psx();
    let at = h.entry - 4;
    for prev in [
        P::Lw {
            rt: R::T0,
            base: R::SP,
            offset: 4,
        },
        P::Beq {
            rs: R::T0,
            rt: R::ZERO,
            target: h.trampoline + 256,
        },
        P::Mfc0 { rt: R::T0, rd: 12 },
    ] {
        let bytes = PsxR3000A::encode_one(&prev, &at).unwrap();
        let opts = Options {
            preceding: Some(bytes.as_slice()),
            ..Options::default()
        };
        assert!(matches!(
            h.check_with(&opts, map, |_| None),
            Err(Error::Boundary)
        ));
        let facts = PsxR3000A::analyze_sequence([(at, &prev)]).unwrap();
        assert!(
            Hook {
                retained: &[&facts],
                ..psx()
            }
            .check(map, |_| None)
            .is_err()
        );
    }
    h.check_with(
        &Options {
            preceding: Some(&[0; 4]),
            ..Options::default()
        },
        map,
        |_| None,
    )
    .unwrap();
    assert!(matches!(
        sh().check_with(
            &Options {
                preceding: Some(&[0, 0xb]),
                ..Options::default()
            },
            map,
            |_| None
        ),
        Err(Error::Boundary)
    ));
}

#[test]
fn a_preceding_literal_load_must_keep_its_entire_pool_outside_the_hook() {
    // MOV.L @(disp,PC),R1 at 0xffe uses the aligned base 0x1000.
    let check = |disp: u8, projection: Option<Vec<u32>>| {
        let bytes = [0xd1, disp];
        let options = Options {
            preceding: Some(&bytes),
            ..Options::default()
        };
        sh().check_with(&options, map, |_| projection.clone())
    };
    for (disp, start) in [(0, 0x1000), (0x40, 0x1100)] {
        assert!(matches!(
            check(disp, Some((start..start + 4).collect())),
            Err(Error::Overlap)
        ));
    }
    for incomplete in [
        None,
        Some(vec![]),
        Some(vec![0x1200]),
        Some((0x1201..0x1205).collect()),
    ] {
        assert!(matches!(check(0x80, incomplete), Err(Error::Overlap)));
    }
    check(0x80, Some((0x1200..0x1204).collect())).unwrap();
}

#[test]
fn moved_literal_requires_the_same_physical_bytes_outside_both_windows() {
    // At 1000, PC+4 + 4*80h = 1204. At 1100 the displacement is 40h.
    let mut h = Hook {
        original: &[0xd1, 0x80, 0, 9],
        payload: &[],
        ..sh()
    };
    let grant = Memory {
        read: &[0x1204, 0x1205, 0x1206, 0x1207],
        write: &[],
        stack: &[],
    };
    let opts = Options {
        memory: Some(grant),
        ..Options::default()
    };
    let project = |_: &sh2::Reference| Some((0x1204..0x1208).collect());
    assert!(matches!(h.check(map, project), Err(Error::Memory(0))));
    let plan = h.check_with(&opts, map, project).unwrap();
    assert_eq!(&plan.body.bytes()[..2], &[0xd1, 0x40]);
    assert_eq!(plan.accesses[0].addresses, [0x1204, 0x1205, 0x1206, 0x1207]);
    h.original = &[0xd1, 0x3f, 0, 9]; // literal at the new body itself
    // Moving the load beyond its pool is impossible.
    assert!(h.check_with(&opts, map, project).is_err());
}

#[test]
fn linked_transfer_requires_the_observed_slot_and_a_proven_destination() {
    use checked_trampoline::{DelayedCall, check_delayed_call};
    let prefix = [
        P::Lui {
            rt: R::AT,
            immediate: 0xa001,
        },
        P::Ori {
            rt: R::AT,
            rs: R::AT,
            immediate: 0x8400,
        },
        P::Jalr {
            rd: R::RA,
            rs: R::AT,
        },
    ];
    let slot = P::Addiu {
        rt: R::S3,
        rs: R::ZERO,
        immediate: 7,
    };
    let bytes = [7, 0, 0x13, 0x24];
    let pc = 0x8001_0084;
    let target = 0xa001_8400;
    let check = |p: &[P], s: &P, b: &[u8], t| check_delayed_call::<PsxR3000A>(pc, p, s, b, t);
    assert_eq!(
        check(&prefix, &slot, &bytes, target).unwrap(),
        DelayedCall {
            instruction: pc + 8,
            slot: pc + 12,
            target,
            return_site: pc + 16,
        }
    );
    for b in [
        &[][..],
        &[6, 0, 0x13, 0x24],
        &bytes[..3],
        &[7, 0, 0x13, 0x24, 0],
    ] {
        assert!(check(&prefix, &slot, b, target).is_err());
    }
    assert!(check(&prefix, &slot, &bytes, target + 4).is_err());
    let mut discarded = prefix.clone();
    discarded[2] = P::Jalr {
        rd: R::ZERO,
        rs: R::AT,
    };
    assert!(matches!(
        check(&discarded, &slot, &bytes, target),
        Err(Error::Link)
    ));
    assert!(check(&prefix[1..], &slot, &bytes, target).is_err());
    assert!(check(&[], &slot, &bytes, target).is_err());
    for s in [
        P::Lw {
            rt: R::T0,
            base: R::SP,
            offset: 0,
        },
        P::Addiu {
            rt: R::RA,
            rs: R::ZERO,
            immediate: 0,
        },
        P::Jr { rs: R::RA },
    ] {
        let b = PsxR3000A::encode_one(&s, &(pc + 12)).unwrap();
        assert!(check(&prefix, &s, b.as_slice(), target).is_err());
    }
    for rd in [R::T0, R::ZERO, R::AT] {
        let mut bad = prefix.clone();
        bad[2] = P::Jalr { rd, rs: R::AT };
        assert!(check(&bad, &slot, &bytes, target).is_err());
    }
    let bsr = [H::Bsr { disp: 0x7e }];
    assert_eq!(
        check_delayed_call::<Sh2>(0x1000, &bsr, &H::Nop, &[0, 9], 0x1100)
            .unwrap()
            .return_site,
        0x1004
    );
    assert!(
        check_delayed_call::<Sh2>(0x1000, &bsr, &H::LdsPr { rm: G::R1 }, &[0x41, 0x2a], 0x1100)
            .is_err()
    );
}

#[test]
fn cross_region_call_needs_an_isolated_target_register_and_physical_space() {
    let at = PL::Gpr(R::AT);
    let temp = PL::Gpr(R::T0);
    let mut opts = Options {
        link: LinkMode::Clobber,
        target_register: Some(&at),
        ..Options::default()
    };
    let mut h = Hook {
        outputs: &[PL::Gpr(R::RA), PL::Gpr(R::AT)],
        trampoline: 0xa001_8400,
        ..psx()
    };
    let plan = h.check_with(&opts, map, |_| None).unwrap();
    assert_eq!(plan.continuation, 4);
    assert_eq!(
        plan.site.instructions(),
        &[
            P::Lui {
                rt: R::AT,
                immediate: 0xa002
            },
            P::Addiu {
                rt: R::AT,
                rs: R::AT,
                immediate: -31744
            },
            P::Jalr {
                rd: R::RA,
                rs: R::AT
            },
            P::nop(),
        ]
    );
    for r in [R::SP, R::RA, R::ZERO, R::T1] {
        let reg = PL::Gpr(r);
        let bad = Options {
            target_register: Some(&reg),
            link: opts.link,
            ..Options::default()
        };
        assert!(matches!(
            h.check_with(&bad, map, |_| None),
            Err(Error::Link)
        ));
    }
    h.outputs = &[PL::Gpr(R::AT), PL::Gpr(R::T0)];
    opts.link = LinkMode::SaveIn(&at);
    assert!(matches!(
        h.check_with(&opts, map, |_| None),
        Err(Error::Link)
    ));
    opts.link = LinkMode::Default;
    assert!(matches!(
        h.check_with(&opts, map, |_| None),
        Err(Error::Link)
    ));
    opts.link = LinkMode::SaveIn(&temp);
    assert!(matches!(
        h.check_with(&opts, map, |_| None),
        Err(Error::Capacity)
    ));
    h.original = &[0; 24];
    let plan = h.check_with(&opts, map, |_| None).unwrap();
    assert_eq!(plan.continuation, 5);
    h.payload = &[P::Ori {
        rt: R::T1,
        rs: R::AT,
        immediate: 0,
    }];
    assert!(h.check_with(&opts, map, |_| None).is_err());
    h.payload = &[];
    h.trampoline = 0xa001_0004;
    assert!(matches!(
        h.check_with(&opts, map, |_| None),
        Err(Error::Overlap)
    ));
}

#[test]
fn sh2_indirect_call_requires_the_matching_immutable_longword() {
    use checked_trampoline::{check_delayed_call, check_sh2_literal_call};
    let target = 0x0604_1234u32;
    let pc = 0x0600_1002;
    let address = 0x0600_1044;
    let pair = [
        H::MovLPcRel {
            rn: G::R0,
            disp: 16,
        },
        H::Jsr { rm: G::R0 },
    ];
    let bytes = target.to_be_bytes();
    let slot = [0, 9];
    assert!(check_delayed_call::<Sh2>(pc, &pair, &H::Nop, &slot, target).is_err());
    let check = |code: &[H; 2], at, data| {
        check_sh2_literal_call(pc, code, &H::Nop, &slot, (at, data), target)
    };
    let edge = check(&pair, address, bytes).unwrap();
    assert_eq!(edge.instruction, pc + 2);
    assert_eq!(edge.slot, pc + 4);
    assert_eq!(edge.return_site, pc + 6);
    assert!(check(&pair, address + 4, bytes).is_err());
    assert!(check(&pair, address, target.to_le_bytes()).is_err());
    assert!(check(&[pair[0], H::Jsr { rm: G::R1 }], address, bytes).is_err());
    assert!(
        check(
            &[H::MovLPcRel { rn: G::R0, disp: 0 }, pair[1]],
            pc + 2,
            bytes
        )
        .is_err()
    );
    assert!(
        check(
            &[
                H::MovWPcRel {
                    rn: G::R0,
                    disp: 31
                },
                pair[1]
            ],
            address,
            bytes
        )
        .is_err()
    );
    assert!(
        check_sh2_literal_call(
            pc,
            &pair,
            &H::Nop,
            &slot,
            (address, address.to_be_bytes()),
            address
        )
        .is_err()
    );
}

#[test]
fn sh2_latches_the_literal_before_the_slot_reuses_the_target_register() {
    // Renesas SH-1/SH-2/SH-DSP Software Manual, sections 6.1.25–26.
    // https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=190
    use checked_trampoline::{check_sh2_literal_call, check_sh2_literal_jump};
    let load = H::MovLPcRel { rn: G::R1, disp: 2 };
    let call = [load, H::Jsr { rm: G::R1 }];
    let jump = [load, H::Jmp { rm: G::R1 }];
    let slot = H::MovWLoad {
        rm: G::R6,
        rn: G::R1,
    };
    let observed = [0x61, 0x61];
    let pc = 0x1002;
    let to = 0x2000_u32;
    let pool = (0x100c, to.to_be_bytes());
    let linked = |pair| check_sh2_literal_call(pc, pair, &slot, &observed, pool, to);
    let unlinked = |pair| check_sh2_literal_jump(pc, pair, &slot, &observed, pool, to);
    assert_eq!(linked(&call).unwrap().return_site, 0x1008);
    let edge = unlinked(&jump).unwrap();
    assert_eq!(
        (edge.instruction, edge.slot, edge.target),
        (0x1004, 0x1006, to)
    );
    assert!(linked(&jump).is_err());
    assert!(unlinked(&call).is_err());
    assert!(unlinked(&[load, H::Jmp { rm: G::R0 }]).is_err());
}

#[test]
fn sh2_jump_requires_the_observed_slot_an_intact_pr_and_exact_pool_binding() {
    use checked_trampoline::check_sh2_literal_jump;
    let pair = [H::MovLPcRel { rn: G::R1, disp: 2 }, H::Jmp { rm: G::R1 }];
    let check = |slot: H, observed: &[u8], at, value: u32| {
        check_sh2_literal_jump(
            0x1000,
            &pair,
            &slot,
            observed,
            (at, value.to_be_bytes()),
            0x2000,
        )
    };
    check(H::Nop, &[0, 9], 0x100c, 0x2000).unwrap();
    assert!(check(H::Nop, &[0, 9], 0x1010, 0x2000).is_err());
    assert!(check(H::Nop, &[0, 9], 0x100c, 0x0020_0000).is_err());
    assert!(check(H::Nop, &[0, 8], 0x100c, 0x2000).is_err());
    assert!(matches!(
        check(H::LdsPr { rm: G::R2 }, &[0x42, 0x2a], 0x100c, 0x2000),
        Err(Error::Link)
    ));
    assert!(check(H::Rts, &[0, 0xb], 0x100c, 0x2000).is_err());
}

#[test]
fn a_standalone_checked_program_excludes_literal_bytes_and_binds_decode_records() {
    use checked_trampoline::ProgramSource;
    use expected_write::ResolvedMachineCode;
    let program = sh2::Assembler::new()
        .emit_all([
            H::MovLPcRel { rn: G::R1, disp: 1 },
            H::Jmp { rm: G::R1 },
            H::Nop,
        ])
        .assemble(0x1002)
        .unwrap();
    let source = ProgramSource::<Sh2>(&program);
    let code = [0xd1, 1, 0x41, 0x2b, 0, 9];
    let mut records = source.decode(&code).unwrap();
    assert_eq!(source.reassemble(&code, &records).unwrap(), code);
    assert!(
        source
            .decode(&[code.as_slice(), &[0, 0, 0x20, 0]].concat())
            .is_err()
    );
    records[1].offset = 4;
    assert!(source.reassemble(&code, &records).is_err());
}

#[test]
fn a_mapped_predecessor_must_survive_both_the_input_and_the_final_plan() {
    use expected_write::{ExpectedWrite, ImageRegion, RegionKind, WriteIntent, WritePlan};
    let h = sh();
    let opts = Options {
        preceding: Some(&[0, 9]),
        ..Options::default()
    };
    let file = |p: &u32| p.checked_sub(0xffe).map(|n| n as usize);
    let prepared = h
        .prepare_writes(&opts, map, |_| None, file, "text")
        .unwrap();
    let layout = WritePlan::new()
        .region(ImageRegion {
            id: "prior".into(),
            range: 0..2,
            kind: RegionKind::Data,
            reason: "conflicting layout test".into(),
        })
        .region(ImageRegion {
            id: "code".into(),
            range: 2..288,
            kind: RegionKind::MachineCode,
            reason: "synthetic code".into(),
        });
    let mut source = [0; 288];
    source[1] = 9;
    source[2..10].copy_from_slice(h.original);
    let image = prepared.apply(&source, layout.clone()).unwrap();
    prepared.audit(&source, &image, layout.clone()).unwrap();
    let mut wrong = source;
    wrong[0] = 1;
    assert!(prepared.apply(&wrong, layout.clone()).is_err());
    let conflict = layout.write(ExpectedWrite {
        id: "other".into(),
        owner: "other".into(),
        offset: 1,
        expected_original: vec![9],
        replacement: vec![11],
        purpose: "change predecessor".into(),
        intent: WriteIntent::Data,
    });
    assert!(prepared.apply(&source, conflict.clone()).is_err());
    let mut changed = image;
    changed[1] = 11;
    assert!(prepared.audit(&source, &changed, conflict).is_err());
    let alias = |p: &u32| {
        if *p >= 0x1100 {
            Some((*p - 0x1100) as usize)
        } else {
            file(p)
        }
    };
    assert!(matches!(
        h.prepare_writes(&opts, map, |_| None, alias, "text"),
        Err(Error::Overlap)
    ));
    assert!(matches!(
        h.prepare_writes(&Options::default(), map, |_| None, alias, "text"),
        Err(Error::Overlap)
    ));
}
