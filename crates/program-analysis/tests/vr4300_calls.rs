//! NEC VR43xx U10504EJ7V0UM00 ch. 16. Hand-encoded words, with
//! independent expected addresses and stack extents.
use program_analysis::{
    ReadyError,
    calls::wide::{Call, Contract, Error, Function, Output, Violation, Vr4300Error, verify_vr4300},
};
use typed_isa_core::PathError;
use vr4300::{GeneralRegister as R, Instruction, StatusFr, decode_word};

const ROOT: u64 = 0xffff_ffff_8000_1000;
const CHILD: u64 = 0xffff_ffff_8000_2000;
const JR: u32 = 0x03e0_0008;
const JAL: u32 = 0x0c00_0800;
const ENTER: u32 = 0x67bd_fff0;
const SAVE: u32 = 0xffbf_0008;
const RESTORE: u32 = 0xdfbf_0008;
const LEAVE: u32 = 0x67bd_0010;

fn code(base: u64, words: &[u32]) -> Vec<(u64, Instruction)> {
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let pc = base + 4 * i as u64;
            (pc, decode_word(*w, pc, StatusFr::Zero).unwrap())
        })
        .collect()
}

fn rejected(err: Vr4300Error, index: usize, want: Violation<u64, R>) {
    match err {
        Error::Path {
            entry,
            source: PathError::Rejected(i, ReadyError::Policy(got)),
        } => {
            assert_eq!((entry, i, got), (ROOT, index, want));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn two_hops_keep_all_pc_bits_and_the_post_slot_stack() {
    // Place the JAL in the last word of its 256 MiB region (p. 436).
    let first = 0xffff_ffff_8fff_fff4;
    let second = 0xffff_ffff_9000_2000;
    let third = 0xffff_ffff_9000_3000;
    let a = code(
        first,
        &[ENTER, SAVE, JAL, 0x67bd_fff0, 0xdfbf_0018, JR, 0x67bd_0020],
    );
    let b = code(second, &[ENTER, SAVE, 0x0c00_0c00, 0, RESTORE, JR, LEAVE]);
    let c = code(third, &[0x27bd_ffe0, JR, 0x27bd_0020]);
    let root = Function::new(first, &a, Contract::default());
    let middle = Function::new(second, &b, Contract::default());
    let leaf = Function::new(third, &c, Contract::default());
    for fr in [StatusFr::Zero, StatusFr::One] {
        let closed = verify_vr4300(&[middle.clone(), root.clone(), leaf.clone()], 16, fr).unwrap();
        assert_eq!(
            closed.calls(first).unwrap(),
            &[Call {
                site: first + 8,
                target: second,
                depth: 32
            }]
        );
        assert_eq!(
            closed.reachable(first).unwrap().collect::<Vec<_>>(),
            [first, second, third]
        );
        assert_eq!(closed.stack(first).unwrap().bound(), Some(80));
        assert_eq!(closed.stack(first).unwrap().local(), 32);
        assert_eq!(closed.stack(second).unwrap().bound(), Some(48));
        let open = verify_vr4300(
            &[
                root.clone(),
                middle.clone(),
                Function::external(third, Contract::default()),
            ],
            16,
            fr,
        )
        .unwrap();
        assert_eq!(open.stack(first).unwrap().bound(), None);
        assert_eq!(open.stack(first).unwrap().checked(), 48);
        assert_eq!(open.assumptions().collect::<Vec<_>>(), [third]);
        assert_eq!(open.calls(third), None);
    }
}

#[test]
fn only_the_full_64_bit_indirect_target_is_an_edge() {
    let other = 0x0000_0000_8000_2000;
    let root = code(
        ROOT,
        &[ENTER, SAVE, 0x0320_f809, 0x3419_0000, RESTORE, JR, LEAVE],
    );
    let check = |sites: &[(u64, u64)]| {
        let caller = Contract {
            requires: &[(R::T9, CHILD..=CHILD)],
            ..Default::default()
        };
        verify_vr4300(
            &[
                Function::new(ROOT, &root, caller).with_indirect_calls(sites),
                Function::external(other, Contract::default()),
                Function::external(CHILD, Contract::default()),
            ],
            16,
            StatusFr::One,
        )
    };
    let proof = check(&[(ROOT + 8, CHILD)]).unwrap();
    assert_eq!(
        proof.reachable(ROOT).unwrap().collect::<Vec<_>>(),
        [ROOT, CHILD]
    );
    assert_eq!(proof.assumptions().collect::<Vec<_>>(), [other, CHILD]);
    rejected(
        check(&[(ROOT + 8, other)]).unwrap_err(),
        2,
        Violation::Indirect(ROOT + 8),
    );
    assert!(check(&[]).is_err());
    assert!(check(&[(ROOT + 8, CHILD); 2]).is_err());
    assert!(check(&[(ROOT, CHILD)]).is_err());
}

#[test]
fn jr_samples_before_its_slot_but_a_promise_holds_afterwards() {
    let run = |words: &[u32], kept: &[R]| {
        let body = code(ROOT, words);
        verify_vr4300(
            &[Function::new(
                ROOT,
                &body,
                Contract {
                    preserves: kept,
                    ..Default::default()
                },
            )],
            8,
            StatusFr::Zero,
        )
    };
    run(&[JR, 0x341f_0001], &[]).unwrap();
    rejected(
        run(&[JR, 0x341f_0001], &[R::RA]).unwrap_err(),
        1,
        Violation::Register(R::RA),
    );
    // Move ra to t0 and back. Moving it back in the slot is too late.
    run(&[0x03e0_4025, 0x341f_0001, 0x0100_f825, JR, 0], &[R::RA]).unwrap();
    rejected(
        run(&[0x03e0_4025, 0x341f_0001, JR, 0x0100_f825], &[]).unwrap_err(),
        2,
        Violation::Link,
    );
}

#[test]
fn a_childs_simultaneous_swap_preserves_distinct_symbols_in_the_same_range() {
    let root = code(ROOT, &[ENTER, SAVE, JAL, 0, RESTORE, JR, LEAVE]);
    // OR t0,a0,zero / OR a0,a1,zero / JR ra / OR a1,t0,zero
    let leaf = code(CHILD, &[0x0080_4025, 0x00a0_2025, JR, 0x0100_2825]);
    let swap = [(R::A0, Output::Entry(R::A1)), (R::A1, Output::Entry(R::A0))];
    let check = |returns: &[(R, Output<R>)]| {
        let caller = Contract {
            requires: &[(R::A0, 1..=2), (R::A1, 1..=2)],
            returns,
            ..Default::default()
        };
        verify_vr4300(
            &[
                Function::new(ROOT, &root, caller),
                Function::new(
                    CHILD,
                    &leaf,
                    Contract {
                        returns: &swap,
                        ..Default::default()
                    },
                ),
            ],
            16,
            StatusFr::Zero,
        )
    };
    check(&swap).unwrap();
    rejected(
        check(&[(R::A0, Output::Entry(R::A0))]).unwrap_err(),
        6,
        Violation::Register(R::A0),
    );
}

#[test]
fn scalar_preconditions_consume_the_full_post_slot_operand() {
    let input = 0x1_0000_0007;
    let result = input + 1;
    let check = |slot: u32| {
        let root = code(ROOT, &[ENTER, SAVE, JAL, slot, RESTORE, JR, LEAVE]);
        let leaf = code(CHILD, &[JR, 0x00a0_1025]); // OR v0,a1,zero
        let caller = Contract {
            requires: &[(R::A0, input..=input)],
            returns: &[(R::V0, Output::Range(result..=result))],
            ..Default::default()
        };
        let callee = Contract {
            requires: &[(R::A1, result..=result)],
            returns: &[(R::V0, Output::Entry(R::A1))],
            ..Default::default()
        };
        verify_vr4300(
            &[
                Function::new(ROOT, &root, caller),
                Function::new(CHILD, &leaf, callee),
            ],
            16,
            StatusFr::One,
        )
    };
    check(0x6485_0001).unwrap(); // DADDIU a1,a0,1
    for slot in [0x2485_0001, 0x3405_0008] {
        rejected(check(slot).unwrap_err(), 3, Violation::Register(R::A1));
    }
}

#[test]
fn return_word_needs_an_explicit_premise_which_each_caller_must_meet() {
    let leaf = code(
        CHILD,
        &[ENTER, 0xafbf_0008, 0x341f_0000, 0x8fbf_0008, JR, LEAVE],
    );
    let run = |pc: u64, word: &[R]| {
        let root = code(pc, &[ENTER, SAVE, JAL, 0, RESTORE, JR, LEAVE]);
        let callee = Contract {
            word_inputs: word,
            preserves: &[R::RA],
            ..Default::default()
        };
        verify_vr4300(
            &[
                Function::new(pc, &root, Contract::default()),
                Function::new(CHILD, &leaf, callee),
            ],
            16,
            StatusFr::One,
        )
    };
    run(ROOT, &[R::RA]).unwrap();
    assert!(run(ROOT, &[]).is_err());
    // A call in a different 64-bit window reaches a corresponding leaf.
    let pc = 0x0000_0000_8000_1000;
    let child = pc + 0x1000;
    let root = code(pc, &[ENTER, SAVE, JAL, 0, RESTORE, JR, LEAVE]);
    let need = Contract {
        word_inputs: &[R::RA],
        ..Default::default()
    };
    assert!(
        matches!(verify_vr4300(&[Function::new(pc,&root,Contract::default()),Function::external(child,need)],16,StatusFr::One),
            Err(Error::Path{entry,source:PathError::Rejected(3,ReadyError::Policy(Violation::Register(R::RA)))}) if entry==pc)
    );
}

#[test]
fn stores_and_reallocation_destroy_spills_at_byte_granularity() {
    let run = |middle: &[u32]| {
        let words = [&[ENTER, SAVE][..], middle, &[RESTORE, JR, LEAVE]].concat();
        let body = code(ROOT, &words);
        verify_vr4300(
            &[Function::new(ROOT, &body, Contract::default())],
            16,
            StatusFr::Zero,
        )
    };
    run(&[0xa3a0_0007]).unwrap(); // SB zero,7(sp), adjacent
    for middle in [&[0xa3a0_0008][..], &[0xa3a0_000f], &[LEAVE, ENTER]] {
        rejected(run(middle).unwrap_err(), 3 + middle.len(), Violation::Link);
    }
    for bad in [
        0xdfbf_0004,
        0xafa0_0010,
        0xafa0_fffc,
        0xac80_0000,
        0x4080_6000,
    ] {
        assert!(run(&[bad]).is_err());
    }
}

#[test]
fn inventory_and_cycles_fail_before_a_closed_bound_can_escape() {
    let root = code(ROOT, &[ENTER, SAVE, JAL, 0, RESTORE, JR, LEAVE]);
    let child = code(CHILD, &[ENTER, SAVE, 0x0c00_0400, 0, RESTORE, JR, LEAVE]);
    let check = |f: &[_]| verify_vr4300(f, 16, StatusFr::Zero);
    let a = Function::new(ROOT, &root, Contract::default());
    let b = Function::new(CHILD, &child, Contract::default());
    assert!(matches!(check(&[a.clone(), b]), Err(Error::Recursion)));
    assert!(matches!(
        check(&[a.clone()]),
        Err(Error::Path {
            source: PathError::Rejected(3, ReadyError::Policy(Violation::Target(CHILD))),
            ..
        })
    ));
    assert!(matches!(
        check(&[a.clone(), Function::external(ROOT + 4, Contract::default())]),
        Err(Error::Inventory(_))
    ));
    assert!(matches!(
        check(&[a.clone(), a]),
        Err(Error::Inventory(ROOT))
    ));
    assert!(matches!(
        check(&[Function::external(ROOT, Contract::default())]),
        Err(Error::Configuration)
    ));
}
