//! Observable obligations across PSX function boundaries.

use program_analysis::{
    ReadyError,
    RegisterValue::{self, *},
    calls::*,
};
use psx_r3000a::{
    Instruction as I,
    Location::{self as L, Gpr},
    Register as R,
};
use typed_isa_core::PathError;

type Code = Vec<(u32, I)>;
type Result = std::result::Result<Proof, Error<psx_r3000a::SemanticError, L>>;
const RET: I = I::Jr { rs: R::RA };
const CALLEE: u32 = 0x1000;

fn placed(pc: u32, ops: impl IntoIterator<Item = I>) -> Code {
    ops.into_iter()
        .enumerate()
        .map(|(i, op)| (pc + i as u32 * 4, op))
        .collect()
}

fn add(rt: R, rs: R, immediate: i16) -> I {
    I::Addiu { rt, rs, immediate }
}
fn sp(n: i16) -> I {
    add(R::SP, R::SP, n)
}
fn save(rt: R, offset: i16) -> I {
    I::Sw {
        rt,
        offset,
        base: R::SP,
    }
}
fn load(rt: R, offset: i16) -> I {
    I::Lw {
        rt,
        offset,
        base: R::SP,
    }
}
fn call(target: u32) -> I {
    I::Jal { target }
}
fn branch(target: u32) -> I {
    I::Bne {
        rs: R::A0,
        rt: R::ZERO,
        target,
    }
}

fn leaf(code: &[(u32, I)], contract: Contract<'_, L>) -> Result {
    verify_psx(&[Function::new(0, code, contract)], 8, |_| false)
}

#[test]
fn a_hook_can_save_one_displaced_register_for_its_caller_without_borrowing_adjacent_words() {
    let caller = placed(
        0,
        [
            sp(-32),
            save(R::RA, 28),
            save(R::S0, 16),
            call(CALLEE),
            I::nop(),
            load(R::RA, 28),
            load(R::S0, 16),
            load(R::S1, 20),
            RET,
            sp(32),
        ],
    );
    let mut hook = placed(
        CALLEE,
        [
            branch(CALLEE + 16),
            save(R::S1, 20),
            I::nop(),
            I::nop(),
            RET,
            add(R::S1, R::ZERO, 4),
        ],
    );
    let check = |ops: &Code, at| {
        verify_psx(
            &[
                Function::new(
                    0,
                    &caller,
                    Contract {
                        preserves: &[Gpr(R::S0), Gpr(R::S1)],
                        ..Default::default()
                    },
                ),
                Function::new(
                    CALLEE,
                    ops,
                    Contract {
                        stack_arguments: 16,
                        saves: &[(at, Gpr(R::S1))],
                        ..Default::default()
                    },
                ),
            ],
            8,
            |_| false,
        )
    };
    check(&hook, 20).unwrap();
    for at in [0, 12, 17, u32::MAX] {
        assert!(matches!(check(&hook, at), Err(Error::Contract(CALLEE))));
    }
    assert!(matches!(
        check(&hook, 32),
        Err(Error::Path { entry: 0, .. })
    ));
    for op in [
        save(R::S1, 16),
        save(R::V0, 20),
        I::Sb {
            rt: R::V1,
            base: R::SP,
            offset: 23,
        },
    ] {
        hook[2].1 = op;
        assert!(matches!(
            check(&hook, 20),
            Err(Error::Path { entry: CALLEE, .. })
        ));
    }
    hook[1].1 = I::nop();
    hook[2].1 = save(R::S1, 20);
    assert!(matches!(
        check(&hook, 20),
        Err(Error::Path { entry: CALLEE, .. })
    ));
    // Both bodies are balanced but the two offsets disagree.
    hook[1].1 = save(R::S1, 24);
    hook[2].1 = I::nop();
    assert!(matches!(
        check(&hook, 24),
        Err(Error::Path {
            entry: 0,
            source: PathError::Rejected(_, ReadyError::Policy(Violation::Preservation(Gpr(R::S1))))
        })
    ));
}

fn wrapper(pc: u32, depth: i16, target: u32, arg: I) -> Code {
    placed(
        pc,
        [
            sp(-depth),
            save(R::RA, depth - 4),
            call(target),
            arg,
            load(R::RA, depth - 4),
            I::nop(),
            RET,
            sp(depth),
        ],
    )
}

fn result(claim: &[(L, RegisterValue<L>)]) -> Contract<'_, L> {
    Contract {
        returns: claim,
        ..Default::default()
    }
}

#[test]
fn slot_parameters_and_guarantees_cross_two_calls_in_any_declaration_order() {
    let outer = wrapper(0, 32, CALLEE, add(R::A0, R::ZERO, 7));
    let mut middle = wrapper(CALLEE, 24, 0x2000, add(R::A0, R::A0, 2));
    middle[5].1 = add(R::V0, R::V0, 1);
    let mut inner = placed(0x2000, [sp(-8), add(R::V0, R::A0, 1), RET, sp(8)]);
    let check = |m: &Code, i: &Code| {
        let first = &[(Gpr(R::V0), UnsignedRange { min: 10, max: 11 })];
        let second = &[(Gpr(R::V0), UnsignedRange { min: 9, max: 10 })];
        let a = Function::new(0, &outer, result(first));
        let b = Function::new(
            CALLEE,
            m,
            Contract {
                stack_arguments: 16,
                requires: &[(Gpr(R::A0), 6..=7)],
                ..result(first)
            },
        );
        let c = Function::new(
            0x2000,
            i,
            Contract {
                stack_arguments: 16,
                requires: &[(Gpr(R::A0), 8..=9)],
                ..result(second)
            },
        );
        verify_psx(&[b, a, c], 8, |_| false)
    };
    let proof = check(&middle, &inner).unwrap();
    assert_eq!(proof.stack(0).unwrap().local(), 32);
    assert_eq!(proof.stack(0).unwrap().bound(), Some(64));
    assert_eq!(
        proof.calls(CALLEE).unwrap(),
        [Call {
            site: CALLEE + 8,
            target: 0x2000,
            depth: 24
        }]
    );
    assert_eq!(proof.calls(0x2000), Some([].as_slice()));
    middle[3].1 = add(R::A0, R::A0, 3);
    assert!(matches!(
        check(&middle, &inner),
        Err(Error::Path {
            entry: CALLEE,
            source: PathError::Rejected(
                3,
                ReadyError::Policy(Violation::Argument(0x2000, Gpr(R::A0)))
            )
        })
    ));
    middle[3].1 = add(R::A0, R::A0, 2);
    inner[1].1 = add(R::V0, R::A0, 2);
    assert!(matches!(
        check(&middle, &inner),
        Err(Error::Path {
            entry: 0x2000,
            source: PathError::Rejected(3, ReadyError::Policy(Violation::Result(Gpr(R::V0))))
        })
    ));
}

#[test]
fn substitute_relative_outputs_simultaneously_from_the_post_slot_arguments() {
    let mut outer = wrapper(4, 8, CALLEE, add(R::A1, R::ZERO, 30));
    outer.insert(0, (0, add(R::A0, R::ZERO, 10)));
    let swap = placed(
        CALLEE,
        [
            add(R::T0, R::A0, 0),
            add(R::A0, R::A1, 4),
            RET,
            add(R::A1, R::T0, -2),
        ],
    );
    let effect = &[
        (
            Gpr(R::A0),
            EntryOffset {
                base: Gpr(R::A1),
                offset: 4,
            },
        ),
        (
            Gpr(R::A1),
            EntryOffset {
                base: Gpr(R::A0),
                offset: -2,
            },
        ),
    ];
    let expected = &[(Gpr(R::A0), Constant(34)), (Gpr(R::A1), Constant(8))];
    verify_psx(
        &[
            Function::new(0, &outer, result(expected)),
            Function::new(CALLEE, &swap, result(effect)),
        ],
        8,
        |_| false,
    )
    .unwrap();
}

#[test]
fn external_assumptions_are_not_definitions_and_do_not_supply_a_stack_bound() {
    let outer = wrapper(0, 16, CALLEE, I::nop());
    let inner = wrapper(CALLEE, 24, 0x2000, I::nop());
    let separate = placed(0x3000, [RET, I::nop()]);
    let check = |preserves: &[L]| {
        verify_psx(
            &[
                Function::new(
                    0,
                    &outer,
                    Contract {
                        preserves: &[Gpr(R::S0)],
                        ..Default::default()
                    },
                ),
                Function::new(
                    CALLEE,
                    &inner,
                    Contract {
                        preserves: &[Gpr(R::S0)],
                        ..Default::default()
                    },
                ),
                Function::external(
                    0x2000,
                    Contract {
                        preserves,
                        ..Default::default()
                    },
                ),
                Function::new(0x3000, &separate, Contract::default()),
                Function::external(0x4000, Contract::default()),
            ],
            8,
            |_| false,
        )
    };
    assert!(matches!(check(&[]), Err(Error::Path { entry: CALLEE, .. })));
    let p = check(&[Gpr(R::S0)]).unwrap();
    assert_eq!(p.assumptions().collect::<Vec<_>>(), [0x2000, 0x4000]);
    assert!(p.reachable(0).unwrap().eq([0, CALLEE, 0x2000]));
    assert!(p.reachable(CALLEE).unwrap().eq([CALLEE, 0x2000]));
    assert!(p.reachable(0x3000).unwrap().eq([0x3000]));
    assert!(p.reachable(0x2000).is_none());
    assert!(p.reachable(0x5000).is_none());
    assert_eq!(p.stack(0).unwrap().checked(), 40);
    assert_eq!(p.stack(0).unwrap().bound(), None);
    assert_eq!(p.stack(0x3000).unwrap().bound(), Some(0));
    assert_eq!(p.stack(0x2000), None);
    assert_eq!(p.calls(0x2000), None);
}

#[test]
fn an_undeclared_volatile_result_and_a_broken_preservation_are_both_rejected() {
    let mut outer = wrapper(0, 8, CALLEE, add(R::V0, R::ZERO, 9));
    let mut inner = placed(CALLEE, [RET, I::nop()]);
    let check = |outer: &Code, inner: &Code, contract: Contract<'_, L>| {
        verify_psx(
            &[
                Function::new(0, outer, result(&[(Gpr(R::V0), Constant(9))])),
                Function::new(CALLEE, inner, contract),
            ],
            8,
            |_| false,
        )
    };
    let preserve = Contract {
        preserves: &[Gpr(R::V0)],
        ..Default::default()
    };
    check(&outer, &inner, preserve).unwrap();
    assert!(check(&outer, &inner, Contract::default()).is_err());
    inner[1].1 = add(R::V0, R::ZERO, 9);
    assert!(check(&outer, &inner, preserve).is_err());
    outer[3].1 = I::nop();
    check(&outer, &inner, result(&[(Gpr(R::V0), Constant(9))])).unwrap();
}

#[test]
fn losing_the_link_in_a_call_slot_or_recovering_it_in_a_return_slot_is_too_late() {
    let mut body = wrapper(0, 8, CALLEE, add(R::RA, R::ZERO, 0));
    let check = |body: &Code| {
        verify_psx(
            &[
                Function::new(0, body, Contract::default()),
                Function::external(CALLEE, Contract::default()),
            ],
            8,
            |_| false,
        )
    };
    assert!(matches!(
        check(&body),
        Err(Error::Path {
            source: PathError::Rejected(3, ReadyError::Policy(Violation::Link)),
            ..
        })
    ));
    body[3].1 = I::nop();
    body[4].1 = load(R::T0, 4);
    body[5].1 = sp(8);
    body[7].1 = add(R::RA, R::T0, 0);
    assert!(matches!(
        check(&body),
        Err(Error::Path {
            source: PathError::Rejected(6, ReadyError::Policy(Violation::Link)),
            ..
        })
    ));
}

#[test]
fn saved_words_cannot_survive_partial_stores_released_frames_or_exposed_scratch() {
    let mut body = placed(
        0,
        [
            sp(-24),
            save(R::RA, 20),
            I::nop(),
            I::nop(),
            call(CALLEE),
            I::nop(),
            load(R::RA, 20),
            I::nop(),
            RET,
            sp(24),
        ],
    );
    let check = |code: &Code, area, scratch| {
        verify_psx(
            &[
                Function::new(0, code, Contract::default()).with_scratch(scratch),
                Function::external(
                    CALLEE,
                    Contract {
                        stack_arguments: area,
                        ..Default::default()
                    },
                ),
            ],
            8,
            |_| true,
        )
    };
    check(&body, 20, 20).unwrap();
    for (area, scratch) in [(24, 0), (16, 21), (28, 0)] {
        assert!(check(&body, area, scratch).is_err());
    }
    for i in 16..24 {
        body[2].1 = I::Sb {
            base: R::SP,
            rt: R::T0,
            offset: i,
        };
        assert_eq!(check(&body, 16, 0).is_ok(), i < 20);
    }
    body[2].1 = sp(24);
    body[3].1 = sp(-24);
    assert!(check(&body, 16, 0).is_err());
    body[2].1 = add(R::T0, R::SP, 20);
    body[3].1 = I::Sw {
        rt: R::S0,
        base: R::T0,
        offset: 0,
    };
    assert!(check(&body, 16, 0).is_err());
}

#[test]
fn require_balanced_aligned_in_bounds_frames_even_when_no_register_is_claimed() {
    for op in [
        save(R::T0, -4),
        save(R::T0, 2),
        load(R::T0, 8),
        load(R::SP, 0),
        add(R::SP, R::ZERO, 0),
        sp(4),
        sp(-1),
        sp(12),
        I::Swl {
            rt: R::T1,
            base: R::SP,
            offset: 1,
        },
    ] {
        let code = placed(0, [sp(-8), op, I::nop(), RET, sp(8)]);
        assert!(leaf(&code, Contract::default()).is_err(), "{:?}", code[1]);
    }
    let body = wrapper(0, 12, CALLEE, I::nop());
    assert!(
        verify_psx(
            &[
                Function::new(0, &body, Contract::default()),
                Function::external(CALLEE, Contract::default()),
            ],
            8,
            |_| false
        )
        .is_err()
    );
    let body = placed(0, [branch(12), I::nop(), sp(-4), RET, I::nop()]);
    assert!(leaf(&body, Contract::default()).is_err());
}

#[test]
fn a_pending_load_on_any_incoming_edge_blocks_that_use_but_allows_an_independent_step() {
    let read = |rt| I::Lw {
        rt,
        base: R::A0,
        offset: 0,
    };
    let mut body = placed(
        0,
        [
            branch(16),
            I::nop(),
            I::J { target: 24 },
            read(R::V0),
            I::J { target: 24 },
            read(R::V1),
            I::nop(),
            RET,
            I::nop(),
        ],
    );
    leaf(&body, Contract::default()).unwrap();
    for r in [R::V0, R::V1] {
        for op in [add(r, R::ZERO, 1), add(R::T0, r, 1)] {
            body[6].1 = op;
            assert!(matches!(leaf(&body,Contract::default()),
                Err(Error::Path{source:PathError::Rejected(6,ReadyError::PendingAccess(Gpr(reg))),..}) if reg==r));
        }
    }
    body[5].1 = I::nop();
    body[6].1 = I::nop();
    leaf(&body, Contract::default()).unwrap();
    body[6].1 = add(R::T0, R::V0, 0);
    assert!(leaf(&body, Contract::default()).is_err());
    body[6].1 = I::nop();
    body[8].1 = read(R::V0);
    assert!(matches!(
        leaf(&body, Contract::default()),
        Err(Error::Path {
            source: PathError::Rejected(8, ReadyError::PendingBoundary(_)),
            ..
        })
    ));
}
