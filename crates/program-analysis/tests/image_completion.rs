//! MIPS32 Vol II JAL, JR, BGEZAL, BEQ. R30xx manual sections on
//! the one-instruction load delay, including a load in a branch slot.
//! Exit declarations are written from the source listing, independently
//! of the graphs, so dropping an edge cannot satisfy these comparisons.
use allegrex::{
    Allegrex, AnalysisPoint as P, GeneralRegister as R, IndirectTarget as I, VfpuPrefixState as V,
};
use program_analysis::{
    ByteSpan, PendingRead,
    memory::{
        AllowedExit::{self, *},
        CompletionError::*,
        ExitSite, Image, ImageContract, ImageEntry, Policy, StorageWindow,
    },
};
const fn site(entry: usize, input: usize, slot_owner: Option<usize>) -> ExitSite {
    ExitSite {
        entry,
        input,
        slot_owner,
    }
}
const fn p(pc: u32) -> P {
    P::new(pc, V::inactive())
}
fn psp(point: P) -> ImageEntry<'static, Allegrex> {
    ImageEntry {
        point,
        locations: &[],
        inputs: &[],
    }
}
fn code(words: &[u32]) -> Vec<(u32, allegrex::Instruction)> {
    words
        .iter()
        .enumerate()
        .map(|(i, &w)| {
            let pc = 0x1000 + 4 * i as u32;
            (pc, allegrex::decode_word(w, pc).unwrap())
        })
        .collect()
}
const CALL: ExitSite = site(0, 1, Some(0));
const NEXT: ExitSite = site(1, 4, Some(3));
const RULES: [(ExitSite, AllowedExit<P, I>); 2] = [
    (
        CALL,
        Call {
            target: p(0x4000),
            resume_entry: 1,
        },
    ),
    (NEXT, Indirect(I::Register(R::S0))),
];
fn policy() -> Policy<'static> {
    Policy {
        writable: &[ByteSpan::ALL],
        ..Policy::default()
    }
}
#[test]
fn every_external_call_must_name_an_independently_verified_continuation() {
    // JAL $4000 / NOP / SW zero,0(zero) / JR s0 / NOP.
    let ops = code(&[0x0c00_1000, 0, 0xac00_0000, 0x0200_0008, 0]);
    let image = Image::<Allegrex>::new(&ops).prepare().unwrap();
    let entries = [psp(p(0x1000)), psp(p(0x1008))];
    let strict = ImageContract {
        exits: &RULES,
        old_reads: &[],
    };
    let diagnostic = image
        .verify_entries(&entries[..1], &Policy::default())
        .unwrap();
    assert_eq!(diagnostic.unreached_inputs(), [2, 3, 4]);
    assert_eq!(diagnostic.opaque_exits().collect::<Vec<_>>(), [CALL]);
    assert!(matches!(
        image.verify_complete(&entries[..1], &policy(), &strict),
        Err(Unreached(2))
    ));
    assert!(matches!(
        image.verify_complete(&entries, &Policy::default(), &strict),
        Err(Entries(_))
    ));
    image.verify_complete(&entries, &policy(), &strict).unwrap();
    let run = |rules: &[_]| {
        image.verify_complete(
            &entries,
            &policy(),
            &ImageContract {
                exits: rules,
                old_reads: &[],
            },
        )
    };
    for (s, target) in [
        (site(0, 0, None), p(0x4000)),
        (CALL, p(0x4004)),
        (CALL, P::new(0x4000, V::unknown())),
    ] {
        assert!(matches!(
            run(&[
                (
                    s,
                    Call {
                        target,
                        resume_entry: 1
                    }
                ),
                RULES[1]
            ]),
            Err(MissingExit(CALL))
        ));
    }
    for index in [0, 2] {
        assert!(matches!(
            run(&[
                (
                    CALL,
                    Call {
                        target: p(0x4000),
                        resume_entry: index
                    }
                ),
                RULES[1]
            ]),
            Err(Resume(CALL))
        ));
    }
    assert!(matches!(run(&[RULES[0]]), Err(MissingExit(NEXT))));
    assert!(matches!(
        run(&[RULES[0], RULES[1], RULES[0]]),
        Err(UnusedExit(2))
    ));
    assert!(matches!(
        image.verify_complete(
            &[psp(p(0x1000)), psp(P::new(0x1008, V::unknown()))],
            &policy(),
            &strict
        ),
        Err(Resume(CALL))
    ));
}

#[test]
fn direct_target_cannot_be_the_inventory_a_literal_or_a_storage_mirror() {
    let ops = code(&[0x0c00_1000, 0, 0xac00_0000, 0x0200_0008, 0]);
    let entries = [psp(p(0x1000)), psp(p(0x1008))];
    let strict = ImageContract {
        exits: &RULES,
        old_reads: &[],
    };
    let inv = Image::<Allegrex>::new(&ops)
        .with_literals(&[(0x4000, [0; 4])])
        .prepare()
        .unwrap();
    assert!(matches!(
        inv.verify_complete(&entries, &policy(), &strict),
        Err(Target(CALL))
    ));
    let ops2 = code(&[0x0c00_0402, 0, 0xac00_0000, 0x0200_0008, 0]);
    let internal = Image::<Allegrex>::new(&ops2).prepare().unwrap();
    let rules = [
        (
            CALL,
            Call {
                target: p(0x1008),
                resume_entry: 1,
            },
        ),
        RULES[1],
    ];
    assert!(matches!(
        internal.verify_complete(
            &entries,
            &policy(),
            &ImageContract {
                exits: &rules,
                ..strict
            }
        ),
        Err(Target(CALL))
    ));
    let inv = Image::<Allegrex>::new(&ops).prepare().unwrap();
    let win = |start, len, offset| StorageWindow {
        logical: ByteSpan::new(start, len).unwrap(),
        space: 4,
        offset,
    };
    for (alias, n, ok) in [(0x1003, 3, false), (0x3000, 3, true), (0x3000, 2, false)] {
        let w = [win(0, 4, 0), win(0x1000, 20, 0x1000), win(0x4000, 4, alias)];
        let policy = policy();
        let mapped = inv.map_storage(&w[..n], &policy).unwrap();
        let result = mapped.verify_complete(&entries, &strict);
        if ok {
            result.unwrap();
        } else {
            assert!(matches!(result, Err(Target(CALL))));
        }
    }
}

#[test]
fn terminal_edges_are_explicit_and_closed_cycles_have_no_exit() {
    let entry = [psp(p(0x1000))];
    // BEQ a0,zero,$1010 / NOP. Both destinations are external.
    let ops = code(&[0x1080_0003, 0]);
    let image = Image::<Allegrex>::new(&ops).prepare().unwrap();
    let rules = [(CALL, External(p(0x1008))), (CALL, External(p(0x1010)))];
    let check = |exits: &[_]| {
        image.verify_complete(
            &entry,
            &Policy::default(),
            &ImageContract {
                exits,
                old_reads: &[],
            },
        )
    };
    check(&rules).unwrap();
    assert!(matches!(check(&rules[..1]), Err(MissingExit(CALL))));
    // J $1000 / NOP.
    let ops = code(&[0x0800_0400, 0]);
    let image = Image::<Allegrex>::new(&ops).prepare().unwrap();
    assert!(matches!(
        image.verify_complete(&entry, &Policy::default(), &ImageContract::default()),
        Err(NoExit(_))
    ));
    for instruction in [0x0491_0003, 0x0100_f809, 0x0000_000c] {
        // BGEZAL a0,$1010, JALR ra,t0, or SYSCALL. No blanket opaque permission.
        let ops = code(&[instruction, 0]);
        let image = Image::<Allegrex>::new(&ops[..if instruction == 12 { 1 } else { 2 }])
            .prepare()
            .unwrap();
        assert!(matches!(
            image.verify_complete(&entry, &Policy::default(), &ImageContract::default()),
            Err(Unsupported(_))
        ));
    }
}

mod ps1 {
    use super::*;
    use psx_r3000a::{IndirectTarget as I, Location::Gpr, PsxR3000A as Cpu, Register as R};
    fn ps(words: &[u32]) -> Vec<(u32, psx_r3000a::Instruction)> {
        words
            .iter()
            .enumerate()
            .map(|(j, &w)| {
                let pc = 0x1000 + 4 * j as u32;
                (pc, psx_r3000a::decode_word(w, pc).unwrap())
            })
            .collect()
    }
    const ENTRY: ImageEntry<'static, Cpu> = ImageEntry {
        point: 0x1000,
        locations: &[Gpr(R::T0), Gpr(R::A0)],
        inputs: &[(Gpr(R::T0), 0x2000), (Gpr(R::A0), 0x3000)],
    };
    #[test]
    fn an_intentional_old_address_is_specific_to_entry_producer_input_and_location() {
        // LW t0,0(a0) / SW zero,0(t0) / JR ra / NOP.
        let ops = ps(&[0x8c88_0000, 0xad00_0000, 0x03e0_0008, 0]);
        let policy = Policy {
            readable: &[ByteSpan::new(0x3000, 4).unwrap()],
            writable: &[ByteSpan::new(0x2000, 4).unwrap()],
            ..Policy::default()
        };
        let image = Image::<Cpu>::new(&ops).prepare().unwrap();
        let exits = [(site(0, 3, Some(2)), Indirect(I::Register(R::RA)))];
        let read = PendingRead {
            producer: 0,
            input: 1,
            location: Gpr(R::T0),
        };
        let diagnostic = image.verify_entries(&[ENTRY], &policy).unwrap();
        assert_eq!(diagnostic.analyses()[0].pending_reads(), &[read]);
        let check = |old_reads: &[_]| {
            image.verify_complete(
                &[ENTRY],
                &policy,
                &ImageContract {
                    exits: &exits,
                    old_reads,
                },
            )
        };
        for old in [
            &[][..],
            &[(1, read)],
            &[(0, PendingRead { input: 2, ..read })],
            &[(
                0,
                PendingRead {
                    producer: 1,
                    ..read
                },
            )],
            &[(
                0,
                PendingRead {
                    location: Gpr(R::A0),
                    ..read
                },
            )],
        ] {
            assert!(matches!(check(old), Err(Pending { entry: 0, read: r }) if r == read));
        }
        check(&[(0, read)]).unwrap();
        assert!(matches!(check(&[(0, read); 2]), Err(UnusedRead(1))));
        let forbidden = Policy {
            protected: &[ByteSpan::new(0x2003, 1).unwrap()],
            ..policy
        };
        assert!(matches!(
            image.verify_complete(
                &[ENTRY],
                &forbidden,
                &ImageContract {
                    exits: &exits,
                    old_reads: &[(0, read)]
                }
            ),
            Err(Entries(_))
        ));
    }

    #[test]
    fn slots_check_all_edges_even_when_the_loaded_register_is_untracked() {
        let entry = ImageEntry::<Cpu> {
            point: 0x1000,
            locations: &[Gpr(R::A0)],
            inputs: &[(Gpr(R::A0), 0x3000)],
        };
        let policy = Policy {
            readable: &[ByteSpan::ALL],
            ..Policy::default()
        };
        // BEQ a0,zero,$100C / LW t0,0(a0) / NOP / ADDU t1,t0,zero / JR ra / NOP.
        let ops = ps(&[0x1080_0002, 0x8c88_0000, 0, 0x0100_4821, 0x03e0_0008, 0]);
        let i = Image::<Cpu>::new(&ops).prepare().unwrap();
        let strict = ImageContract {
            exits: &[(site(0, 5, Some(4)), Indirect(I::Register(R::RA)))],
            old_reads: &[],
        };
        let read = PendingRead {
            producer: 1,
            input: 3,
            location: Gpr(R::T0),
        };
        assert!(matches!(
            i.verify_complete(&[entry], &policy, &strict),
            Err(Pending { entry: 0, read: r }) if r == read
        ));
        for (jump, approved) in [
            (0x03e0_0008, Indirect(I::Register(R::RA))),
            (0x0800_1000, External(0x4000)),
        ] {
            let ops = ps(&[jump, 0x8c88_0000]);
            let inv = Image::<Cpu>::new(&ops).prepare().unwrap();
            let strict = ImageContract {
                exits: &[(CALL, approved)],
                old_reads: &[],
            };
            assert!(matches!(
                inv.verify_complete(&[ENTRY], &policy, &strict),
                Err(PendingExit { site: CALL, location }) if location == Gpr(R::T0)
            ));
        }
    }
    #[test]
    fn proven_merge_forwarding_needs_no_read_exception() {
        // LWL t0,3(a0) / LWR t0,0(a0) / NOP / JR ra / NOP.
        let ops = ps(&[0x8888_0003, 0x9888_0000, 0, 0x03e0_0008, 0]);
        let inv = Image::<Cpu>::new(&ops).prepare().unwrap();
        let strict = ImageContract {
            exits: &[(site(0, 4, Some(3)), Indirect(I::Register(R::RA)))],
            old_reads: &[],
        };
        let policy = Policy {
            readable: &[ByteSpan::ALL],
            ..Policy::default()
        };
        let report = inv.verify_complete(&[ENTRY], &policy, &strict).unwrap();
        assert!(report.analyses()[0].pending_reads().is_empty());
    }
}

#[test]
fn a_cycle_of_paired_continuations_is_not_an_exit() {
    // Entry 0 starts at J $1000. Calling $4000 resumes at entry 1.
    // Entry 1 calls $8000 and resumes at entry 0.
    let ops = code(&[0x0c00_1000, 0, 0x0c00_2000, 0, 0x0800_0400, 0]);
    let entries = [psp(p(0x1010)), psp(p(0x1008))];
    let rules = [
        RULES[0],
        (
            site(1, 3, Some(2)),
            Call {
                target: p(0x8000),
                resume_entry: 0,
            },
        ),
    ];
    let image = Image::<Allegrex>::new(&ops).prepare().unwrap();
    assert!(matches!(
        image.verify_complete(
            &entries,
            &Policy::default(),
            &ImageContract {
                exits: &rules,
                old_reads: &[]
            }
        ),
        Err(NoExit(_))
    ));
}

#[test]
fn a_prefix_setting_slot_cannot_be_approved_as_an_ordinary_scalar_slot() {
    // JAL $4000 / VPFXS / SW zero,0(zero) / JR s0 / NOP.
    let ops = code(&[0x0c00_1000, 0xdc00_00e4, 0xac00_0000, 0x0200_0008, 0]);
    let entries = [psp(p(0x1000)), psp(p(0x1008))];
    let image = Image::<Allegrex>::new(&ops).prepare().unwrap();
    let result = image.verify_complete(
        &entries,
        &policy(),
        &ImageContract {
            exits: &RULES,
            old_reads: &[],
        },
    );
    let Err(Entries(program_analysis::memory::EntryErrors::Failed(errors))) = result else {
        panic!()
    };
    assert!(matches!(
        &errors[..],
        [(
            0,
            program_analysis::memory::ImageError::Analysis(program_analysis::AnalysisError::Flow(
                typed_isa_core::FlowError::UnsafeSlot(1)
            ))
        )]
    ));
}
