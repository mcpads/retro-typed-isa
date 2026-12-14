use program_analysis::calls::{
    Contract, Function, Origin, Permit, WordContract, WordProof, WordStore, verify_psx,
    verify_psx_with_words,
};
use psx_r3000a::{
    Instruction as I,
    Location::{self as L, Gpr},
    Register as R,
};

const CELL: u32 = 0x400;
const OTHER: u32 = 0x404;
const SWAP: u32 = 0x100;
const WORK: u32 = 0x200;
const RET: I = I::Jr { rs: R::RA };
const ARG: L = Gpr(R::A0);
const OUT: L = Gpr(R::V0);

fn code(at: u32, ops: &[I]) -> Vec<(u32, I)> {
    ops.iter()
        .enumerate()
        .map(|(i, op)| (at + 4 * i as u32, op.clone()))
        .collect()
}

fn lw(rt: R, base: R, offset: i16) -> I {
    I::Lw { rt, base, offset }
}
fn sw(rt: R, base: R, offset: i16) -> I {
    I::Sw { rt, base, offset }
}
fn add(rt: R, rs: R, immediate: i16) -> I {
    I::Addiu { rt, rs, immediate }
}

fn swap() -> Vec<(u32, I)> {
    code(
        SWAP,
        &[
            lw(R::V0, R::ZERO, CELL as i16),
            I::nop(),
            RET,
            sw(R::A0, R::ZERO, CELL as i16),
        ],
    )
}

fn exchange(body: &[(u32, I)]) -> Function<'_, I, L> {
    Function::new(SWAP, body, Contract::default()).with_words(WordContract {
        preserves: &[OTHER],
        writes: &[(CELL, Origin::Register(ARG))],
        returns: &[(OUT, CELL)],
    })
}

fn caller() -> Vec<(u32, I)> {
    code(
        0,
        &[
            add(R::SP, R::SP, -16),
            sw(R::RA, R::SP, 12),
            I::Jal { target: SWAP },
            add(R::A0, R::ZERO, 0),
            sw(R::V0, R::SP, 8),
            I::Jal { target: WORK },
            I::nop(),
            lw(R::A0, R::SP, 8),
            I::Jal { target: SWAP },
            I::nop(),
            lw(R::RA, R::SP, 12),
            add(R::SP, R::SP, 16),
            RET,
            I::nop(),
        ],
    )
}

fn check(
    body: &[(u32, I)],
    setter: &[(u32, I)],
    scratch: u32,
    capture: bool,
) -> Result<WordProof<L>, program_analysis::calls::Error<psx_r3000a::SemanticError, L>> {
    let mut root = Function::new(0, body, Contract::default()).with_scratch(scratch);
    if capture {
        root = root.with_captures(&[(8, CELL)]);
    } else {
        root = root.with_words(WordContract {
            preserves: &[CELL],
            ..Default::default()
        });
    }
    verify_psx_with_words(
        &[
            root,
            exchange(setter),
            Function::external(
                WORK,
                Contract {
                    stack_arguments: 8,
                    ..Default::default()
                },
            ),
        ],
        8,
        &[],
        &[CELL, OTHER],
        |_| Permit::Word(CELL),
    )
}

#[test]
fn exchange_and_restore_survive_a_call_that_clobbers_the_cell() {
    let body = caller();
    let setter = swap();
    let proof = check(&body, &setter, 8, false).unwrap();
    assert_eq!(
        proof.inputs(8).unwrap().origin(&ARG),
        Some(Origin::Constant(0))
    );
    assert_eq!(
        proof.inputs(20).unwrap().word(CELL),
        Some(Origin::Constant(0))
    );
    assert_eq!(proof.inputs(32).unwrap().word(CELL), None);
    assert_eq!(
        proof.inputs(32).unwrap().origin(&ARG),
        Some(Origin::Word(CELL))
    );
    assert_eq!(
        proof.store(SWAP + 12),
        Some(&WordStore {
            address: CELL,
            source: Some(Origin::Register(ARG))
        })
    );
    assert_eq!(proof.graph.stack(0).unwrap().bound(), None);
    assert!(check(&body, &setter, 9, false).is_err());
    for (i, bad) in [
        (0, lw(R::V0, R::ZERO, OTHER as i16)),
        (1, add(R::V0, R::ZERO, 0)),
        (3, sw(R::V0, R::ZERO, CELL as i16)),
        (3, sw(R::A0, R::ZERO, OTHER as i16)),
    ] {
        let mut wrong = setter.clone();
        wrong[i].1 = bad;
        assert!(check(&body, &wrong, 8, false).is_err());
    }
    for bad in [lw(R::A0, R::SP, 4), add(R::A0, R::ZERO, 0), I::nop()] {
        let mut wrong = body.clone();
        wrong[7].1 = bad;
        assert!(check(&wrong, &setter, 8, false).is_err());
    }
}

#[test]
fn a_named_exchange_captures_the_value_at_the_call_even_if_it_was_unknown() {
    let mut ops: Vec<_> = caller().into_iter().map(|(_, i)| i).collect();
    ops.splice(2..2, [I::Jal { target: WORK }, I::nop()]);
    let body = code(0, &ops);
    let setter = swap();
    let run = |captures: &[(u32, u32)]| {
        verify_psx_with_words(
            &[
                Function::new(0, &body, Contract::default()).with_captures(captures),
                exchange(&setter),
                Function::external(WORK, Contract::default()),
            ],
            8,
            &[],
            &[CELL, OTHER],
            |_| Permit::Word(CELL),
        )
    };
    let proof = run(&[(16, CELL)]).unwrap();
    assert_eq!(proof.inputs(16).unwrap().word(CELL), None);
    assert_eq!(
        proof.inputs(40).unwrap().origin(&ARG),
        Some(Origin::Captured {
            site: 16,
            word: CELL
        })
    );
    assert_eq!(run(&[]).unwrap().inputs(40).unwrap().origin(&ARG), None);
    for bad in [
        &[(16, OTHER)][..],
        &[(8, CELL)],
        &[(4, CELL)],
        &[(16, CELL), (16, CELL)],
    ] {
        assert!(run(bad).is_err());
    }
}

#[test]
fn an_indirect_destination_requires_an_exact_store_on_every_path() {
    let mut body = code(
        0,
        &[
            add(R::SP, R::SP, -8),
            sw(R::RA, R::SP, 4),
            add(R::T1, R::ZERO, WORK as i16),
            I::nop(),
            sw(R::T1, R::ZERO, CELL as i16),
            lw(R::T0, R::ZERO, CELL as i16),
            I::nop(),
            I::Jalr {
                rs: R::T0,
                rd: R::RA,
            },
            add(R::T0, R::ZERO, 0),
            lw(R::RA, R::SP, 4),
            add(R::SP, R::SP, 8),
            RET,
            I::nop(),
        ],
    );
    let leaf = code(WORK, &[RET, I::nop()]);
    let run = |body: &[(u32, I)]| {
        verify_psx_with_words(
            &[
                Function::new(0, body, Contract::default()).with_indirect_calls(&[(28, WORK)]),
                Function::new(WORK, &leaf, Contract::default()),
            ],
            8,
            &[],
            &[CELL],
            |_| Permit::Word(CELL),
        )
    };
    let result = run(&body).unwrap();
    assert_eq!(result.graph.stack(0).unwrap().bound(), Some(8));
    assert_eq!(result.graph.calls(0).unwrap()[0].target, WORK);
    assert_eq!(
        result.inputs(28).unwrap().origin(&Gpr(R::T0)),
        Some(Origin::Constant(0))
    );
    body[2].1 = I::Beq {
        rs: R::A0,
        rt: R::ZERO,
        target: 20,
    };
    body[3].1 = add(R::T1, R::ZERO, WORK as i16);
    assert!(run(&body).is_err());
}

#[test]
fn partial_stores_wrong_permissions_and_bad_domains_are_rejected() {
    let run = |op: I, words: &[u32], permit: Permit| {
        let body = code(0, &[RET, op]);
        verify_psx_with_words(
            &[Function::new(0, &body, Contract::default())],
            4,
            &[],
            words,
            |_| permit,
        )
    };
    let exact = sw(R::ZERO, R::ZERO, CELL as i16);
    let expected = Permit::Word(CELL);
    assert!(run(exact.clone(), &[CELL], expected).is_ok());
    for words in [&[][..], &[CELL, CELL], &[CELL + 1], &[CELL, 4], &[CELL, 0]] {
        assert!(run(exact.clone(), words, expected).is_err());
    }
    for op in [
        I::Sb {
            rt: R::ZERO,
            base: R::ZERO,
            offset: CELL as i16 + 3,
        },
        I::Sh {
            rt: R::ZERO,
            base: R::ZERO,
            offset: CELL as i16 + 2,
        },
        I::Swr {
            rt: R::ZERO,
            base: R::ZERO,
            offset: CELL as i16 + 1,
        },
    ] {
        for grant in [expected, Permit::Disjoint] {
            assert!(run(op.clone(), &[CELL], grant).is_err());
        }
    }
    assert!(run(exact.clone(), &[CELL], Permit::Disjoint).is_err());
    assert!(run(exact.clone(), &[CELL], Permit::Word(OTHER)).is_err());
    assert!(run(sw(R::ZERO, R::A1, 0), &[CELL], expected).is_err());
    let setter = swap();
    assert!(verify_psx(&[exchange(&setter)], 4, |_| true).is_err());
}

#[test]
fn even_an_empty_word_query_observes_the_arguments_after_the_slot() {
    let body = code(
        0,
        &[
            add(R::SP, R::SP, -8),
            sw(R::RA, R::SP, 4),
            I::Jal { target: WORK },
            add(R::A0, R::ZERO, 17),
            lw(R::RA, R::SP, 4),
            add(R::SP, R::SP, 8),
            RET,
            I::nop(),
        ],
    );
    let proof = verify_psx_with_words(
        &[
            Function::new(0, &body, Contract::default()),
            Function::external(WORK, Contract::default()),
        ],
        8,
        &[],
        &[],
        |_| Permit::Reject,
    )
    .unwrap();
    assert_eq!(
        proof.inputs(8).unwrap().origin(&ARG),
        Some(Origin::Constant(17))
    );
    assert!(proof.inputs(12).is_none());
}

#[test]
fn a_pair_of_swapped_outputs_uses_the_same_pre_call_state() {
    let mut inner = code(
        SWAP,
        &[
            lw(R::T0, R::ZERO, CELL as i16),
            lw(R::T1, R::ZERO, OTHER as i16),
            I::Addu {
                rd: R::V0,
                rs: R::T0,
                rt: R::ZERO,
            },
            sw(R::T1, R::ZERO, CELL as i16),
            RET,
            sw(R::V0, R::ZERO, OTHER as i16),
        ],
    );
    let body = code(
        0,
        &[
            add(R::SP, R::SP, -8),
            sw(R::RA, R::SP, 4),
            sw(R::A0, R::ZERO, CELL as i16),
            I::Jal { target: SWAP },
            sw(R::ZERO, R::ZERO, OTHER as i16),
            I::Jal { target: WORK },
            I::nop(),
            lw(R::RA, R::SP, 4),
            add(R::SP, R::SP, 8),
            RET,
            I::nop(),
        ],
    );
    let run = |inner: &[(u32, I)]| {
        let effects = WordContract {
            preserves: &[],
            writes: &[(CELL, Origin::Word(OTHER)), (OTHER, Origin::Word(CELL))],
            returns: &[(OUT, CELL)],
        };
        verify_psx_with_words(
            &[
                Function::new(0, &body, Contract::default()),
                Function::new(SWAP, inner, Contract::default()).with_words(effects),
                Function::external(WORK, Contract::default()),
            ],
            8,
            &[],
            &[CELL, OTHER],
            |s| match s.pc {
                8 | 0x10c => Permit::Word(CELL),
                16 | 0x114 => Permit::Word(OTHER),
                _ => Permit::Reject,
            },
        )
    };
    let proof = run(&inner).unwrap();
    let inputs = proof.inputs(20).unwrap();
    assert_eq!(inputs.word(CELL), Some(Origin::Constant(0)));
    assert_eq!(inputs.word(OTHER), Some(Origin::Register(ARG)));
    assert_eq!(inputs.origin(&OUT), Some(Origin::Register(ARG)));
    inner[2].1 = add(R::V0, R::T0, 1);
    assert!(run(&inner).is_err());
}

#[test]
fn invalid_word_guarantees_are_rejected_even_on_unused_external_entries() {
    let body = code(0, &[RET, I::nop()]);
    let run = |contract, effects| {
        verify_psx_with_words(
            &[
                Function::new(0, &body, Contract::default()),
                Function::external(WORK, contract).with_words(effects),
            ],
            4,
            &[],
            &[CELL],
            |_| Permit::Reject,
        )
        .is_err()
    };
    let empty = Contract::default();
    let writes = [(CELL, Origin::Constant(0))];
    for bad in [
        WordContract {
            preserves: &[CELL, CELL],
            ..Default::default()
        },
        WordContract {
            preserves: &[CELL],
            writes: &writes,
            ..Default::default()
        },
        WordContract {
            writes: &[(CELL, Origin::Word(OTHER))],
            ..Default::default()
        },
        WordContract {
            writes: &[(CELL, Origin::Register(Gpr(R::SP)))],
            ..Default::default()
        },
        WordContract {
            writes: &[(
                CELL,
                Origin::Captured {
                    site: 0,
                    word: CELL,
                },
            )],
            ..Default::default()
        },
        WordContract {
            returns: &[(OUT, CELL), (OUT, CELL)],
            ..Default::default()
        },
        WordContract {
            returns: &[(Gpr(R::ZERO), CELL)],
            ..Default::default()
        },
    ] {
        assert!(run(empty, bad));
    }
    let effect = WordContract {
        returns: &[(OUT, CELL)],
        ..Default::default()
    };
    assert!(run(
        Contract {
            preserves: &[OUT],
            ..empty
        },
        effect
    ));
    assert!(run(
        Contract {
            returns: &[(OUT, program_analysis::RegisterValue::Constant(1))],
            ..empty
        },
        effect
    ));
    assert!(run(
        Contract {
            requires: &[(ARG, 2..=3)],
            ..empty
        },
        WordContract {
            writes: &[(CELL, Origin::Register(ARG))],
            ..Default::default()
        }
    ));
}
