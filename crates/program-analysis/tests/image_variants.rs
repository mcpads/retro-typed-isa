//! Exit addresses, byte spans and failure order from verification/entry-checks.md.
#![cfg(any(feature = "z80-core", feature = "w65c816"))]
use program_analysis::{
    ByteSpan,
    memory::{
        AllowedExit::External, CompletionError::*, EntryErrors, ExitSite, Image, ImageContract,
        ImageEntry, Policy,
    },
};

fn span(at: u32, n: u32) -> ByteSpan {
    ByteSpan::new(at, n).unwrap()
}
fn site(entry: usize, input: usize) -> ExitSite {
    ExitSite {
        entry,
        input,
        slot_owner: None,
    }
}

#[cfg(feature = "z80-core")]
mod zilog {
    use super::*;
    use program_analysis::memory::{ImageError, Reason, StorageWindow, Violation};
    use z80::{
        ByteRegister::*,
        Condition, Instruction as I,
        Location::{self, ByteRegister as R},
        Z80,
    };
    const REG: [Location; 6] = [R(B), R(C), R(D), R(E), R(H), R(L)];
    const COPY: [(u16, I); 2] = [(2, I::LdDEA), (0, I::Ldir)];
    fn start(n: u32) -> [(Location, u32); 6] {
        [
            (R(B), 0),
            (R(C), n),
            (R(D), 0xc0),
            (R(E), 0),
            (R(H), 0x80),
            (R(L), 0),
        ]
    }
    fn entry(inputs: &[(Location, u32)]) -> ImageEntry<'_, Z80> {
        ImageEntry {
            point: 0,
            locations: &REG,
            inputs,
        }
    }
    fn window(start: u32, n: u32, offset: u32) -> StorageWindow {
        StorageWindow {
            logical: span(start, n),
            space: 1,
            offset,
        }
    }

    #[test]
    fn same_pc_has_independent_counts_and_own_approvals() {
        let image = Image::<Z80>::new(&COPY).prepare().unwrap();
        let policy = Policy {
            readable: &[span(0x8000, 2)],
            writable: &[span(0xc000, 3)],
            protected: &[],
        };
        let inputs = [start(1), start(2)];
        let entries = inputs.each_ref().map(|x| entry(x));
        let rules = [(site(1, 0), External(3)), (site(0, 0), External(3))];
        let contract = ImageContract {
            exits: &rules,
            old_reads: &[],
        };
        assert!(matches!(
            image.verify_complete(&entries, &policy, &contract),
            Err(Entries(_))
        ));
        let report = image
            .verify_repeat_complete(&entries, &policy, &contract)
            .unwrap();
        assert_eq!(
            report.external_exits().collect::<Vec<_>>(),
            [(site(0, 0), &3), (site(1, 0), &3)]
        );
        assert_eq!(report.missing_points(&[0, 2]).collect::<Vec<_>>(), [1]);
        assert_eq!(report.analyses().len(), 2);
        for (a, n) in report.analyses().iter().zip([1, 2]) {
            assert_eq!(a.blocks(0).unwrap()[0].lengths(), n..=n);
            assert_eq!(a.values_before(1, &R(E)), Some(vec![n]));
        }
        assert!(
            matches!(image.verify_repeat_complete(&entries,&policy,&ImageContract{exits:&rules[1..],old_reads:&[]}),Err(MissingExit(s)) if s==site(1,0))
        );
        assert!(matches!(
            image.verify_repeat_complete(&entries[..1], &policy, &contract),
            Err(UnusedExit(0))
        ));
        assert!(matches!(
            image.verify_repeat_entries(&[], &policy),
            Err(EntryErrors::Empty)
        ));
    }

    #[test]
    fn failed_continuations_keep_declaration_order_across_successes() {
        let image = Image::<Z80>::new(&COPY).prepare().unwrap();
        let policy = Policy {
            readable: &[span(0x8000, 3)],
            writable: &[span(0xc000, 2)],
            protected: &[],
        };
        let inputs = [start(2), start(1), start(3)];
        let entries = inputs.each_ref().map(|x| entry(x));
        let Err(EntryErrors::Failed(errors)) = image.verify_repeat_entries(&entries, &policy)
        else {
            panic!("two failing entries")
        };
        assert_eq!(errors.len(), 2);
        for ((index, e), (i, input_index)) in errors.into_iter().zip([(0, 0), (2, 1)]) {
            assert_eq!(index, i);
            assert!(
                matches!(e, ImageError::Memory(Violation::Operand{input,reason:Reason::Outside{bytes},..}) if input==input_index && bytes==span(0xc002,1))
            );
        }
    }

    #[test]
    fn repeat_writes_and_external_targets_check_separate_storage_bytes() {
        let image = Image::<Z80>::new(&COPY).prepare().unwrap();
        let policy = Policy {
            readable: &[span(0x8000, 2)],
            writable: &[span(0xc000, 3)],
            protected: &[],
        };
        let inputs = start(2);
        let entries = [entry(&inputs)];
        let contract = ImageContract {
            exits: &[(site(0, 0), External(3))],
            old_reads: &[],
        };
        for (end, target, valid) in [(32, 3, true), (1, 3, false), (32, 0, false)] {
            let mapped = image
                .map_storage(
                    &[
                        window(0, 3, 0),
                        window(3, 1, target),
                        window(0xc000, 2, 16),
                        window(0xc002, 1, end),
                    ],
                    &policy,
                )
                .unwrap();
            assert_eq!(mapped.verify_repeat_entries(&entries).is_ok(), end != 1);
            let accepted = mapped.verify_repeat_complete(&entries, &contract);
            assert_eq!(accepted.is_ok(), valid);
            if target == 0 {
                assert!(matches!(accepted,Err(Target(s)) if s==site(0,0)));
            }
        }
    }

    const BRANCH: [(u16, I); 3] = [
        (5, I::LdDEA),
        (2, I::JpCond(Condition::Nz, 0x20)),
        (0, I::AluImm(z80::AluOperation::Cp, 0)),
    ];
    fn compare(inputs: &[(Location, u32)]) -> ImageEntry<'_, Z80> {
        ImageEntry {
            point: 0,
            locations: &[R(A)],
            inputs,
        }
    }
    #[test]
    fn guarded_obligations_follow_execution_but_exits_remain_structural() {
        let image = Image::<Z80>::new(&BRANCH).prepare().unwrap();
        let policy = Policy::default();
        let entries = [compare(&[(R(A), 1)]), compare(&[]), compare(&[(R(A), 0)])];
        let rules = [(site(0, 0), External(6)), (site(0, 1), External(0x20))];
        let contract = ImageContract {
            exits: &rules,
            old_reads: &[],
        };
        let Err(EntryErrors::Failed(errors)) = image.verify_guarded_entries(&entries, &policy)
        else {
            panic!("unknown or equal A must check DE")
        };
        assert_eq!(errors.iter().map(|x| x.0).collect::<Vec<_>>(), [1, 2]);
        let one = &entries[..1];
        let report = image
            .verify_guarded_complete(one, &policy, &contract)
            .unwrap();
        assert!(report.unreached_inputs().is_empty());
        assert!(!report.analyses()[0].guarded().reachable(2));
        assert!(
            matches!(image.verify_guarded_complete(one,&policy,&ImageContract{exits:&rules[1..],old_reads:&[]}),Err(MissingExit(s)) if s==site(0,0))
        );
        for offset in [0, 12] {
            let m = image
                .map_storage(&[window(0, 7, 0), window(0x20, 1, offset)], &policy)
                .unwrap();
            assert!(m.verify_guarded_entries(one).is_ok());
            assert_eq!(
                m.verify_guarded_complete(one, &contract).is_ok(),
                offset != 0
            );
        }
    }

    #[test]
    fn graph_coverage_and_exit_paths_survive_both_policies() {
        let code = [(0, I::Jp(0)), (7, I::Nop)];
        let p = Policy::default();
        for n in [1, 2] {
            let image = Image::<Z80>::new(&code[..n]).prepare().unwrap();
            for r in [
                image
                    .verify_guarded_complete(&[entry(&[])], &p, &ImageContract::default())
                    .map(|_| ()),
                image
                    .verify_repeat_complete(&[entry(&[])], &p, &ImageContract::default())
                    .map(|_| ()),
            ] {
                if n == 1 {
                    assert!(matches!(r,Err(NoExit(s)) if s==site(0,0)));
                } else {
                    assert!(matches!(r, Err(Unreached(1))));
                }
            }
        }
    }
}

#[cfg(feature = "w65c816")]
#[test]
fn mvn_reaches_a_distinct_wrapped_byte_on_the_second_entry() {
    use w65c816::{
        AccumulatorView::Full, AnalysisPoint, CodeLocation, CpuMode, Location::Register,
        RegisterLocation::*, W65C816M8X8, Width::Eight, decode_bytes,
    };
    let mode = CpuMode::NATIVE_M8_X8;
    let pc = |offset| CodeLocation::new(0x80, offset);
    let point = |offset| AnalysisPoint::new(pc(offset), mode);
    let code = [(
        pc(0),
        decode_bytes(&[0x54, 0x34, 0x12], mode.widths())
            .unwrap()
            .instruction,
    )];
    let image = Image::<W65C816M8X8>::new(&code).prepare().unwrap();
    let regs = [Accumulator(Full), X(Eight), Y(Eight)].map(Register);
    let inputs = [0, 1].map(|c| {
        [
            (regs[0].clone(), c),
            (regs[1].clone(), 0),
            (regs[2].clone(), 255),
        ]
    });
    let entries = inputs.each_ref().map(|values| ImageEntry {
        point: point(0),
        locations: &regs,
        inputs: values,
    });
    let contract = ImageContract {
        exits: &[
            (site(0, 0), External(point(3))),
            (site(1, 0), External(point(3))),
        ],
        old_reads: &[],
    };
    let policy = Policy {
        readable: &[span(0x120000, 2)],
        writable: &[span(0x3400ff, 1), span(0x340000, 1)],
        protected: &[],
    };
    image
        .verify_repeat_complete(&entries, &policy, &contract)
        .unwrap();
    let short = Policy {
        writable: &policy.writable[..1],
        ..policy
    };
    assert!(
        matches!(image.verify_repeat_complete(&entries,&short,&contract),Err(Entries(EntryErrors::Failed(v))) if v.len()==1 && v[0].0==1)
    );
}
