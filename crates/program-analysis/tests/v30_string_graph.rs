//! NEC U11301E pp. 25–36, 61–64, 69–71, 124–128 and Appendix A.
//! Compute expected bus addresses and branch destinations directly from
//! the bytes and entry conditions, independently of the string plan.
#![cfg(feature = "v30")]
use program_analysis::{
    AnalysisError, ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{
        AllowedExit, CompletionError, EntryErrors, ExitSite, Image, ImageContract, ImageEntry,
        ImageError, ImagePart, MappedError, Policy, Reason, StorageTarget, StorageWindow,
        Violation,
        strings::{
            Direction::{Backward, Forward},
            StringAnalysis,
        },
    },
};
use typed_isa_core::AccessKind::{Read, Write};
use v30::{
    AnalysisPoint, CodeLocation,
    Flag::{Carry, Direction, Zero},
    Instruction, InterruptState,
    Location::{self as L, Flag, Register8 as Byte, Register16 as Word, SegmentRegister as Seg},
    Register8 as B, Register16 as W,
    SegmentRegister::{DS, ES, SS},
    V30,
};

fn pc(off: u16) -> CodeLocation {
    CodeLocation { seg: 0x1800, off }
}

fn at(off: u16) -> AnalysisPoint {
    AnalysisPoint::new(pc(off), InterruptState::Enabled)
}

fn code(bytes: &[u8]) -> Vec<(CodeLocation, Instruction)> {
    v30::verify_placed_program(bytes, pc(0))
        .unwrap()
        .into_iter()
        .map(|op| (op.location, op.instruction))
        .collect()
}

fn span(first: u32, len: u32) -> ByteSpan {
    ByteSpan::new(first, len).unwrap()
}

const REGS: [L; 15] = [
    Word(W::CX),
    Word(W::SI),
    Word(W::DI),
    Seg(DS),
    Seg(ES),
    Word(W::AX),
    Byte(B::AL),
    Byte(B::AH),
    Byte(B::CL),
    Byte(B::CH),
    Flag(Direction),
    Flag(Zero),
    Flag(Carry),
    Word(W::SP),
    Seg(SS),
];

fn analyze(bytes: &[u8], inputs: &[(L, u32)]) -> RegisterAnalysis<V30> {
    RegisterAnalysis::analyze_with_inputs(&code(bytes), at(0), &REGS, inputs).unwrap()
}

fn index(a: &StringAnalysis<V30>, input: usize) -> usize {
    let g = a.ordinary().graph();
    (0..g.facts().instructions().len())
        .find(|&i| g.input_index(i) == Some(input))
        .unwrap()
}

fn start(count: u32) -> [(L, u32); 5] {
    [
        (Word(W::CX), count),
        (Word(W::SI), 0xffff),
        (Word(W::DI), 0xfffe),
        (Seg(DS), 0x2000),
        (Seg(ES), 0x3000),
    ]
}

#[test]
fn copy_wraps_both_offsets_and_checks_the_store_after_completion() {
    // CLD / REP MOVSB / MOV [DI],AL. The ordinary store uses DS.
    let ordinary = analyze(&[0xfc, 0xf3, 0xa4, 0x88, 5], &start(3));
    let policy = Policy {
        readable: &[span(0x2ffff, 1), span(0x20000, 2)],
        writable: &[span(0x3fffe, 2), span(0x30000, 1), span(0x20001, 1)],
        protected: &[],
    };
    assert!(matches!(
        ordinary.verify_memory(&policy),
        Err(Violation::Operand {
            input: 1,
            reason: Reason::Address(Error::Unsupported),
            ..
        })
    ));
    let a = ordinary.with_strings(Some(Backward)).unwrap();
    assert!(a.ordinary().graph().successors(1).unwrap().contains(&1));
    assert_eq!(a.plans(1).unwrap().len(), 1);
    assert_eq!(a.values_before(1, &Word(W::CX)), Some(vec![3]));
    for (l, n) in [
        (Word(W::SI), 2),
        (Word(W::DI), 1),
        (Word(W::CX), 0),
        (Byte(B::CH), 0),
        (Byte(B::CL), 0),
        (Flag(Direction), 0),
    ] {
        assert_eq!(a.values_after(1, &l), Some(vec![n]));
        assert_eq!(a.values_before(2, &l), Some(vec![n]));
    }
    a.verify_memory(&policy).unwrap();
    for (input, operand, address) in [(1, 5, 0x30000), (2, 0, 0x20001)] {
        assert_eq!(
            a.verify_memory(&Policy {
                protected: &[span(address, 1)],
                ..policy
            }),
            Err(Violation::Operand {
                input,
                operand,
                kind: Write,
                reason: Reason::Protected { region: 0, address }
            })
        );
    }
}

#[test]
fn zero_count_keeps_accumulator_and_flags_without_demanding_addresses() {
    // MOV AX,1234h / STC / STD / REP LODSB / REPE CMPSB / JC outside / MOV [DI],AL
    let raw = [
        0xb8, 0x34, 0x12, 0xf9, 0xfd, 0xf3, 0xac, 0xf3, 0xa6, 0x72, 2, 0x88, 5,
    ];
    let a = analyze(&raw, &[(Word(W::CX), 0)])
        .with_strings(None)
        .unwrap();
    for i in [3, 4] {
        assert_eq!(a.plans(i).unwrap()[0].lengths(), 0..=0);
        assert_eq!(a.plans(i).unwrap()[0].events().count(), 0);
        for (l, value) in [
            (Word(W::AX), 0x1234),
            (Byte(B::AL), 0x34),
            (Byte(B::AH), 0x12),
            (Flag(Carry), 1),
            (Flag(Direction), 1),
        ] {
            assert_eq!(a.values_after(i, &l), Some(vec![value]));
        }
    }
    assert_eq!(a.branch_taken(5), Some(true));
    assert!(!a.reachable(6));
    assert_eq!(a.values_before(6, &Word(W::CX)), None);
    a.verify_memory(&Policy::default()).unwrap();
    assert!(matches!(
        analyze(&raw, &[]).with_strings(None),
        Err(Violation::Operand {
            input: 3,
            reason: Reason::Address(Error::Unresolved),
            ..
        })
    ));
    assert!(matches!(
        RegisterAnalysis::<V30>::analyze_with_inputs(
            &code(&raw),
            at(0),
            &REGS,
            &[(Word(W::CX), 65536)]
        ),
        Err(AnalysisError::Input(0))
    ));
    // A port string cannot be approved even under the zero-count contract.
    assert!(matches!(
        analyze(&[0xf3, 0x6c], &[(Word(W::CX), 0)]).with_strings(None),
        Err(Violation::Operand {
            reason: Reason::Address(Error::Unsupported),
            ..
        })
    ));
}

#[test]
fn a_loaded_byte_kills_only_the_modified_accumulator_views_and_a_bare_word_steps() {
    // MOV AX,1234 / STD / REP LODSB / LODSW / REP LODSB (now zero).
    let a = analyze(
        &[0xb8, 0x34, 0x12, 0xfd, 0xf3, 0xac, 0xad, 0xf3, 0xac],
        &start(2),
    )
    .with_strings(None)
    .unwrap();
    assert_eq!(a.values_after(2, &Word(W::AX)), None);
    assert_eq!(a.values_after(2, &Byte(B::AL)), None);
    assert_eq!(a.values_after(2, &Byte(B::AH)), Some(vec![0x12]));
    assert_eq!(a.values_after(3, &Byte(B::AH)), None);
    assert_eq!(a.values_after(2, &Word(W::SI)), Some(vec![0xfffd]));
    assert_eq!(a.values_after(4, &Word(W::SI)), Some(vec![0xfffb]));
    assert_eq!(a.values_after(4, &Word(W::DI)), Some(vec![0xfffe]));
    a.verify_memory(&Policy {
        readable: &[span(0x2fffd, 3)],
        ..Policy::default()
    })
    .unwrap();
}

#[test]
fn an_unknown_direction_and_a_flags_restore_keep_both_write_ranges() {
    for (raw, dir, i) in [
        (&[0xf3, 0xaa][..], None, 0),
        (&[0xfc, 0x9d, 0xf3, 0xaa], Some(Forward), 2),
    ] {
        let mut input = start(2).to_vec();
        input.extend([(Seg(SS), 0x4000), (Word(W::SP), 0x200)]);
        let a = analyze(raw, &input).with_strings(dir).unwrap();
        assert_eq!(a.plans(i).unwrap().len(), 2);
        assert_eq!(a.values_before(i, &Flag(Direction)), Some(vec![0, 1]));
        assert_eq!(a.values_after(i, &Word(W::DI)), Some(vec![0, 0xfffc]));
        let policy = Policy {
            readable: &[span(0x40200, 2)],
            writable: &[span(0x3fffd, 3)],
            protected: &[],
        };
        a.verify_memory(&policy).unwrap();
        for address in [0x3fffd, 0x3ffff] {
            assert_eq!(
                a.verify_memory(&Policy {
                    protected: &[span(address, 1)],
                    ..policy
                }),
                Err(Violation::Operand {
                    input: i,
                    operand: 1,
                    kind: Write,
                    reason: Reason::Protected { region: 0, address }
                })
            );
        }
    }
}

#[test]
fn early_comparisons_carry_their_own_count_flag_and_store_address() {
    // JCXZ exits on exhaustion. Only early stops reach the condition
    // below it. The test branch must be false at each such stop.
    for (prefix, op, jump, flag, value) in [
        (0xf2, 0xae, 0x75, Zero, 1),  // REPNE SCASB, JNE
        (0xf3, 0xa6, 0x74, Zero, 0),  // REPE CMPSB, JE
        (0x65, 0xae, 0x72, Carry, 0), // REPC SCASB, JC
        (0x64, 0xa6, 0x73, Carry, 1), // REPNC CMPSB, JNC
    ] {
        let raw = [prefix, op, 0xe3, 4, jump, 2, 0x88, 5];
        let a = analyze(&raw, &start(3))
            .with_strings(Some(Forward))
            .unwrap();
        assert_eq!(a.values_before(1, &Word(W::CX)), Some(vec![0, 1, 2]));
        assert_eq!(a.branch_taken(1), None);
        assert_eq!(a.values_before(2, &Word(W::CX)), Some(vec![1, 2]));
        assert_eq!(a.values_before(2, &Flag(flag)), Some(vec![value]));
        assert_eq!(a.branch_taken(2), Some(false));
        assert_eq!(a.values_before(3, &Word(W::DI)), Some(vec![0, 0xffff]));
        let policy = Policy {
            readable: &[span(0x20000, 0x20000)],
            writable: &[span(0x2ffff, 1), span(0x20000, 1)],
            protected: &[],
        };
        a.verify_memory(&policy).unwrap();
        for address in [0x2ffff, 0x20000] {
            assert!(matches!(
                a.verify_memory(&Policy {
                    protected: &[span(address, 1)],
                    ..policy
                }),
                Err(Violation::Operand { input: 3, .. })
            ));
        }
    }
    // The last comparison may yield equality or inequality.
    for jump in [0x74, 0x75] {
        let a = analyze(&[0xf3, 0xa6, jump, 2, 0x88, 5], &start(1))
            .with_strings(Some(Forward))
            .unwrap();
        assert_eq!(a.branch_taken(1), None);
        assert!(a.reachable(2));
    }
}

#[test]
fn only_the_internal_repeat_edge_is_collapsed() {
    // REP STOSB / MOV DI,40h / MOV CX,1 / JMP back to REP.
    let raw = [0xf3, 0xaa, 0xbf, 0x40, 0, 0xb9, 1, 0, 0xeb, 0xf6];
    let a = analyze(
        &raw,
        &[(Word(W::CX), 1), (Word(W::DI), 0x20), (Seg(ES), 0x3000)],
    )
    .with_strings(Some(Forward))
    .unwrap();
    assert_eq!(a.values_before(0, &Word(W::DI)), Some(vec![0x20, 0x40]));
    assert_eq!(a.values_before(0, &Word(W::CX)), Some(vec![1]));
    assert_eq!(a.plans(0).unwrap().len(), 2);
    assert_eq!(
        a.verify_memory(&Policy {
            writable: &[span(0x30020, 1)],
            ..Policy::default()
        }),
        Err(Violation::Operand {
            input: 0,
            operand: 0,
            kind: Write,
            reason: Reason::Outside {
                bytes: span(0x30040, 1)
            }
        })
    );

    // Ordinary LOOP to its own PC executes twice. STOS sees zero.
    let looped = analyze(&[0xe2, 0xfe, 0xf3, 0xaa], &[(Word(W::CX), 2)])
        .with_strings(Some(Forward))
        .unwrap();
    assert_eq!(looped.values_before(0, &Word(W::CX)), Some(vec![1, 2]));
    assert_eq!(looped.values_after(0, &Word(W::CX)), Some(vec![0, 1]));
    assert_eq!(looped.branch_taken(0), None);
    assert_eq!(looped.plans(1).unwrap()[0].lengths(), 0..=0);
    looped.verify_memory(&Policy::default()).unwrap();
}

#[test]
fn loop_tests_the_decremented_counter_and_unknowns_keep_both_arms() {
    // LOOP outside / REP STOSB. CX=0 becomes 65535. CX=1 falls through.
    let raw = [0xe2, 2, 0xf3, 0xaa];
    for (count, taken, result) in [(0, true, 65535), (1, false, 0), (257, true, 256)] {
        let a = analyze(&raw, &[(Word(W::CX), count)])
            .with_strings(None)
            .unwrap();
        assert_eq!(a.branch_taken(0), Some(taken));
        assert_eq!(a.values_after(0, &Word(W::CX)), Some(vec![result]));
        assert_eq!(a.values_after(0, &Byte(B::CL)), Some(vec![result % 256]));
        assert_eq!(a.values_after(0, &Byte(B::CH)), Some(vec![result / 256]));
        assert_eq!(a.reachable(1), !taken);
    }
    for jump in [0xe0, 0xe1, 0xe2, 0xe3, 0x75, 0x7f] {
        assert!(matches!(
            analyze(&[jump, 2, 0xf3, 0xaa], &[]).with_strings(None),
            Err(Violation::Operand {
                input: 1,
                reason: Reason::Address(Error::Unresolved),
                ..
            })
        ));
    }
}

#[test]
fn widening_never_truncates_memory_obligations_or_guesses_a_stop() {
    let raw = [0xf3, 0xa6, 0x88, 5];
    let input = [
        (Word(W::CX), 257),
        (Word(W::SI), 0),
        (Word(W::DI), 0),
        (Seg(DS), 0x2000),
        (Seg(ES), 0x3000),
    ];
    let a = analyze(&raw, &input).with_strings(Some(Forward)).unwrap();
    assert_eq!(a.plans(0).unwrap()[0].lengths(), 1..=257);
    for register in [W::CX, W::SI, W::DI] {
        assert_eq!(a.values_after(0, &Word(register)), None);
    }
    let policy = Policy {
        readable: &[span(0x20000, 256), span(0x30000, 257)],
        writable: &[span(0x20000, 0x10000)],
        protected: &[],
    };
    assert_eq!(
        a.verify_memory(&policy),
        Err(Violation::Operand {
            input: 0,
            operand: 513,
            kind: Read,
            reason: Reason::Outside {
                bytes: span(0x20100, 1)
            }
        })
    );
    assert_eq!(
        a.verify_memory(&Policy {
            readable: &[span(0x20000, 0x20000)],
            ..policy
        }),
        Err(Violation::Operand {
            input: 1,
            operand: 0,
            kind: Write,
            reason: Reason::Address(Error::Unresolved)
        })
    );

    // INC DI / JNE back / REP STOSB. Unknown outcomes permit too many
    // starts, including writes outside the first 256 addresses.
    let looped = [0x47, 0x75, 0xfd, 0xf3, 0xaa];
    assert!(matches!(
        analyze(&looped, &start(1)).with_strings(Some(Forward)),
        Err(Violation::Operand {
            input: 2,
            reason: Reason::Address(Error::Unresolved),
            ..
        })
    ));
}

#[test]
fn a_full_counter_copy_includes_the_last_read_and_write() {
    let a = analyze(&[0xf3, 0xa4], &start(65535))
        .with_strings(Some(Forward))
        .unwrap();
    assert_eq!(a.values_after(0, &Word(W::SI)), Some(vec![0xfffe]));
    assert_eq!(a.values_after(0, &Word(W::DI)), Some(vec![0xfffd]));
    let policy = Policy {
        readable: &[span(0x20000, 0x10000)],
        writable: &[span(0x30000, 0x10000)],
        protected: &[span(0x3fffc, 1)],
    };
    assert_eq!(
        a.verify_memory(&policy),
        Err(Violation::Operand {
            input: 0,
            operand: 131069,
            kind: Write,
            reason: Reason::Protected {
                region: 0,
                address: 0x3fffc
            }
        })
    );
}

#[test]
fn a_bus_wrap_splits_operands_and_a_segment_straddle_refuses_the_plan() {
    let raw = [0xf3, 0xab];
    let a = analyze(
        &raw,
        &[(Word(W::CX), 1), (Word(W::DI), 15), (Seg(ES), 0xffff)],
    )
    .with_strings(Some(Forward))
    .unwrap();
    assert_eq!(
        a.verify_memory(&Policy {
            writable: &[span(0xfffff, 1)],
            ..Policy::default()
        }),
        Err(Violation::Operand {
            input: 0,
            operand: 1,
            kind: Write,
            reason: Reason::Outside { bytes: span(0, 1) }
        })
    );
    assert!(matches!(
        analyze(
            &raw,
            &[(Word(W::CX), 2), (Word(W::DI), 0xfffd), (Seg(ES), 0x3000)]
        )
        .with_strings(Some(Forward)),
        Err(Violation::Operand {
            input: 0,
            operand: 1,
            kind: Write,
            reason: Reason::Address(Error::Unsupported)
        })
    ));
}

fn window(first: u32, len: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: span(first, len),
        space: 1,
        offset,
    }
}

#[test]
fn a_late_write_cannot_change_detached_code_by_segment_or_storage_alias() {
    let mut items = code(&[0xf3, 0xaa]);
    items.insert(0, (pc(8), code(&[0x90]).remove(0).1));
    let image = Image::<V30>::new(&items).prepare().unwrap();
    let policy = Policy {
        writable: &[span(0x18007, 2), span(0x30000, 2)],
        ..Policy::default()
    };
    let run = |es, di| [(Word(W::CX), 2), (Word(W::DI), di), (Seg(ES), es)];
    assert!(matches!(
        image.verify_strings(at(0), &REGS, &run(0x17ff, 0x17), Some(Forward), &policy),
        Err(ImageError::Write {
            input: 1,
            operand: 1,
            part: ImagePart::Instruction(0),
            address: 0x18008
        })
    ));
    let inputs = run(0x3000, 0);
    let logical = image
        .verify_strings(at(0), &REGS, &inputs, Some(Forward), &policy)
        .unwrap();
    assert_eq!(index(&logical, 1), 0);
    let code_window = window(0x18000, 9, 0);
    let mapped = image
        .map_storage(&[code_window, window(0x30000, 2, 7)], &policy)
        .unwrap();
    assert!(matches!(
        mapped.verify_strings(at(0), &REGS, &inputs, Some(Forward)),
        Err(MappedError::Alias {
            input: 1,
            operand: 1,
            address: 0x30001,
            alias: 0x18008,
            target: StorageTarget::Image(ImagePart::Instruction(0))
        })
    ));
    let gap = image
        .map_storage(&[code_window, window(0x30000, 1, 7)], &policy)
        .unwrap();
    assert!(matches!(
        gap.verify_strings(at(0), &REGS, &inputs, Some(Forward)),
        Err(MappedError::Unmapped {
            input: 1,
            operand: 1,
            address: 0x30001
        })
    ));
}

#[test]
fn batches_keep_each_direction_and_require_structural_external_targets() {
    let items = code(&[0xf3, 0xaa]);
    let image = Image::<V30>::new(&items).prepare().unwrap();
    let inputs = [(Word(W::CX), 2), (Word(W::DI), 0x10), (Seg(ES), 0x3000)];
    let entries = [Forward, Backward].map(|d| {
        (
            ImageEntry {
                point: at(0),
                locations: &REGS,
                inputs: &inputs,
            },
            Some(d),
        )
    });
    let policy = Policy {
        writable: &[span(0x3000f, 3)],
        ..Policy::default()
    };
    let one = Policy {
        writable: &[span(0x30010, 2)],
        ..policy
    };
    let Err(EntryErrors::Failed(errors)) = image.verify_string_entries(&entries, &one) else {
        panic!("second entry must fail");
    };
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].0, 1);
    assert!(matches!(
        image.verify_string_complete(&entries, &policy, &ImageContract::default()),
        Err(CompletionError::MissingExit(ExitSite {
            entry: 0,
            input: 0,
            slot_owner: None
        }))
    ));
    let exits = [0, 1].map(|entry| {
        (
            ExitSite {
                entry,
                input: 0,
                slot_owner: None,
            },
            AllowedExit::External(at(2)),
        )
    });
    let contract = ImageContract {
        exits: &exits,
        old_reads: &[],
    };
    image
        .verify_string_complete(&entries, &policy, &contract)
        .unwrap();

    let check = |windows: &[StorageWindow]| {
        image
            .map_storage(windows, &policy)
            .unwrap()
            .verify_string_complete(&entries, &contract)
    };
    let data = window(0x3000f, 3, 0x100);
    let result = check(&[window(0x18000, 3, 0), data]).unwrap();
    for (analysis, final_di) in result.analyses().iter().zip([0x12, 0xe]) {
        assert_eq!(analysis.values_after(0, &Word(W::DI)), Some(vec![final_di]));
    }
    // The external byte must be mapped and distinguishable from code.
    let code = window(0x18000, 2, 0);
    for invalid in [vec![code, data], vec![code, data, window(0x18002, 1, 0)]] {
        assert!(matches!(check(&invalid), Err(CompletionError::Target(_))));
    }
}

#[cfg(feature = "v30mz")]
#[test]
fn mz_keeps_source_first_comparisons_and_placement_selected_cs() {
    let graph = |raw: &[u8], inputs: &[(L, u32)]| {
        let ops = v30mz::verify_placed_program(raw, pc(0))
            .unwrap()
            .into_iter()
            .map(|op| (op.location, op.instruction))
            .collect::<Vec<_>>();
        RegisterAnalysis::<v30mz::V30Mz>::analyze_with_inputs(&ops, at(0), &REGS, inputs)
            .unwrap()
            .with_strings(Some(Backward))
            .unwrap()
    };
    let a = graph(&[0xfc, 0xf3, 0xa6, 0xe3, 2, 0x88, 5], &start(3));
    assert_eq!(a.values_before(3, &Word(W::DI)), Some(vec![0, 0xffff]));
    assert_eq!(
        a.verify_memory(&Policy::default()),
        Err(Violation::Operand {
            input: 1,
            operand: 0,
            kind: Read,
            reason: Reason::Outside {
                bytes: span(0x2ffff, 1)
            }
        })
    );

    // CLD / CS:REP MOVSB / REP STOSB. DS is absent.
    let inputs = [
        (Word(W::CX), 2),
        (Word(W::SI), 0x20),
        (Word(W::DI), 0x10),
        (Seg(ES), 0x3000),
    ];
    let b = graph(&[0xfc, 0x2e, 0xf3, 0xa4, 0xf3, 0xaa], &inputs);
    assert_eq!(b.values_after(2, &Word(W::DI)), Some(vec![0x12]));
    b.verify_memory(&Policy {
        readable: &[span(0x18020, 2)],
        writable: &[span(0x30010, 2)],
        protected: &[],
    })
    .unwrap();
}

#[test]
fn unsigned_comparison_cannot_be_both_equal_and_below() {
    // REPE SCASB / JNE out / JNC out / MOV [DI],AL. The write would
    // require AL = ES:[DI] and AL < ES:[DI] in the same subtraction.
    let both = [0xf3, 0xae, 0x75, 4, 0x73, 2, 0x88, 5];
    let read_only = Policy {
        readable: &[ByteSpan::ALL],
        ..Policy::default()
    };
    for n in [1, 3, 257] {
        let a = analyze(&both, &start(n))
            .with_strings(Some(Forward))
            .unwrap();
        assert_eq!(a.branch_taken(1), None);
        assert_eq!(a.branch_taken(2), Some(true), "CX = {n}");
        assert!(!a.reachable(3));
        a.verify_memory(&read_only).unwrap();
    }
    // At CX=0 neither flag comes from a subtraction. A previous
    // instruction could have set both. STC can also make both true
    // immediately after a successful comparison.
    let zero = analyze(&both, &start(0))
        .with_strings(Some(Forward))
        .unwrap();
    assert!(zero.reachable(3));
    assert!(matches!(
        zero.verify_memory(&read_only),
        Err(Violation::Operand {
            input: 3,
            kind: Write,
            ..
        })
    ));
    let set_carry = [0xf3, 0xae, 0xf9, 0x75, 4, 0x73, 2, 0x88, 5];
    let changed = analyze(&set_carry, &start(3))
        .with_strings(Some(Forward))
        .unwrap();
    assert!(changed.reachable(4));
    assert_eq!(changed.values_before(4, &Word(W::DI)), Some(vec![1]));
    assert!(matches!(
        changed.verify_memory(&read_only),
        Err(Violation::Operand {
            input: 4,
            kind: Write,
            ..
        })
    ));
}

#[test]
fn scalar_and_string_entries_share_explicit_zero_and_carry() {
    // JBE +1 / NOP / NOP. No comparison supplied these flags.
    for (z, c) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        let base = analyze(&[0x76, 1, 0x90, 0x90], &[(Flag(Zero), z), (Flag(Carry), c)]);
        let scalar = base.guarded();
        let take = z != 0 || c != 0;
        assert_eq!(scalar.branch_taken(0), Some(take));
        scalar
            .certificate()
            .check(&base, &Policy::default())
            .unwrap();
        let strings = base.with_strings(Some(Forward)).unwrap();
        assert_eq!(strings.branch_taken(0), Some(take));
        let cert = strings.certificate();
        assert_eq!(cert.states[0][0].zero, Some(z != 0));
        assert_eq!(cert.states[0][0].carry, Some(c != 0));
        cert.check(strings.ordinary(), Some(Forward), &Policy::default())
            .unwrap();
        let other = analyze(
            &[0x76, 1, 0x90, 0x90],
            &[(Flag(Zero), 1 - z), (Flag(Carry), c)],
        );
        assert!(
            cert.check(&other, Some(Forward), &Policy::default())
                .is_err()
        );
    }
    for flag in [
        Zero,
        Carry,
        v30::Flag::Parity,
        v30::Flag::Sign,
        v30::Flag::Overflow,
    ] {
        let l = Flag(flag);
        assert!(
            RegisterAnalysis::<V30>::analyze_with_inputs(
                &code(&[0x90]),
                at(0),
                std::slice::from_ref(&l),
                &[(l.clone(), 2)]
            )
            .is_err()
        );
    }
}

#[test]
fn zero_count_repeat_preserves_its_caller_condition() {
    // REPE CMPSB / JZ +2 / MOV [DI],AL / NOP. Only the string graph
    // discharges the repeats. The scalar API cannot grant one iteration.
    let raw = [0xf3, 0xa6, 0x74, 2, 0x88, 5, 0x90];
    for zero in [0, 1] {
        let base = analyze(&raw, &[(Word(W::CX), 0), (Flag(Zero), zero)]);
        assert!(base.guarded().verify_memory(&Policy::default()).is_err());
        let strings = base.with_strings(Some(Forward)).unwrap();
        assert_eq!(strings.branch_taken(1), Some(zero == 1));
        assert_eq!(strings.verify_memory(&Policy::default()).is_ok(), zero == 1);
        assert_eq!(
            strings
                .certificate()
                .check(strings.ordinary(), Some(Forward), &Policy::default())
                .is_ok(),
            zero == 1
        );
    }
}

#[test]
fn arithmetic_preserves_sibling_bytes_and_loop_counter_views() {
    // STC / ADC AH,0 / INC AL / LOOP +1 / NOP / NOP.
    let base = analyze(
        &[0xf9, 0x80, 0xd4, 0, 0xfe, 0xc0, 0xe2, 1, 0x90, 0x90],
        &[(Word(W::AX), 0xff7f), (Word(W::CX), 0x0100)],
    );
    let g = base.guarded();
    assert_eq!(g.values_after(1, &Word(W::AX)), Some(vec![0x007f]));
    assert_eq!(g.values_after(2, &Word(W::AX)), Some(vec![0x0080]));
    assert_eq!(g.assignments_before(3), Some(1 << 11)); // S, CY and V.
    assert_eq!(g.branch_taken(3), Some(true));
    for (location, n) in [(Word(W::CX), 0xff), (Byte(B::CL), 0xff), (Byte(B::CH), 0)] {
        assert_eq!(g.values_after(3, &location), Some(vec![n]));
    }
    g.certificate().check(&base, &Policy::default()).unwrap();
}

#[test]
fn native_segment_end_store_keeps_both_offset_pieces_when_guarded() {
    // MOV [BX],AX via ModR/M. Native word wrap differs from a carry
    // through A19. The second byte is at DS:0, not (DS+1000h):0.
    let base = RegisterAnalysis::<V30>::analyze_with_inputs(
        &code(&[0x7a, 2, 0x89, 7, 0x90]),
        at(0),
        &[Word(W::BX), Seg(DS)],
        &[(Word(W::BX), 0xffff), (Seg(DS), 0x2000)],
    )
    .unwrap();
    let g = base.guarded();
    let mut parts = [span(0x2ffff, 1), span(0x30000, 1)];
    let ok = |writable: &[ByteSpan]| {
        let policy = Policy {
            writable,
            ..Policy::default()
        };
        let result = g.verify_memory(&policy).is_ok();
        assert_eq!(g.certificate().check(&base, &policy).is_ok(), result);
        result
    };
    assert!(!ok(&parts));
    parts[1] = span(0x20000, 1);
    assert!(ok(&parts));
}
