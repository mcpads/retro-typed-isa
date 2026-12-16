//! First destinations of exact word partitions, including the signed boundary.
use program_analysis::calls::*;
use sh4::{
    FpscrState, FpuPrecision, FpuTransferSize, GeneralRegisterLocation as G, Instruction as I,
    Location as L, Register as R,
};
use std::ops::RangeInclusive;

const MODE: FpscrState = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);
const fn reg(r: R) -> L {
    L::General(G::Primary(r))
}

const FIELD: FieldRead<'_, L> = FieldRead {
    site: 0,
    base: reg(R::R4),
    offset: 0,
    destination: reg(R::R0),
    uses: &[2, 10],
};
const DISPATCH: [I; 12] = [
    I::MovLLoad {
        rm: R::R4,
        rn: R::R0,
    },
    I::CmpEqImm { imm: -1 },
    I::Bt { disp: 4 },  // 16
    I::Bra { disp: 0 }, // 10, through a slot
    I::Nop,
    I::CmpEqImm { imm: 2 },
    I::Bf { disp: 2 }, // 20
    I::Nop,
    I::Nop,
    I::Nop,
    I::Rts,
    I::Nop,
];
const ROUTES: FieldRoutes<'_> = FieldRoutes {
    input: FieldInput::Loaded(0),
    cases: &[(u32::MAX..=u32::MAX, 16), (2..=2, 14)],
    otherwise: 20,
};
type Failure = Error<sh4::SemanticError, L>;

fn check(
    ops: &[I],
    read: FieldRead<'_, L>,
    updates: &[FieldUpdate],
    routes: &[FieldRoutes<'_>],
) -> Result<Proof, Failure> {
    let code = ops
        .iter()
        .enumerate()
        .map(|(i, &op)| (i as u32 * 2, op))
        .collect::<Vec<_>>();
    let reads = [read];
    let f = Function::new(0, &code, Contract::default())
        .with_field_reads(&reads)
        .with_field_updates(updates)
        .with_field_routes(routes);
    verify_sh4_with_literals(&[f], MODE, 4, &[], |_| true)
}

fn failure(result: Result<Proof, Failure>) -> RouteError {
    match result.unwrap_err() {
        Error::Route(e) => e,
        e => panic!("{e}"),
    }
}

#[test]
fn immediate_eq_sign_extension_polarity_and_default_are_independent_of_field_uses() {
    check(&DISPATCH, FIELD, &[], &[ROUTES]).unwrap();
    for (i, op, error) in [
        (
            1,
            I::CmpEqImm { imm: 1 },
            RouteError::Mismatch(0, 1, 20, 16),
        ),
        (
            2,
            I::Bt { disp: 3 },
            RouteError::Mismatch(0, u32::MAX, 16, 14),
        ),
        (6, I::Bt { disp: 2 }, RouteError::Mismatch(0, 0, 20, 14)),
        (
            5,
            I::CmpEqImm { imm: 4 },
            RouteError::Mismatch(0, 2, 14, 20),
        ),
    ] {
        let mut ops = DISPATCH;
        ops[i] = op;
        check(&ops, FIELD, &[], &[]).unwrap();
        assert_eq!(failure(check(&ops, FIELD, &[], &[ROUTES])), error);
    }
}

#[test]
fn no_slot_effect_side_entry_or_unchecked_backward_edge() {
    for (i, op, pc) in [
        (4, I::MovImm { rn: R::R1, imm: 0 }, 8),
        (8, I::Bt { disp: -5 }, 16), // from a stop back into the decision
        (6, I::Bf { disp: -7 }, 12), // to the first comparison
    ] {
        let mut ops = DISPATCH;
        ops[i] = op;
        check(&ops, FIELD, &[], &[]).unwrap();
        assert!(
            matches!(failure(check(&ops, FIELD, &[], &[ROUTES])), RouteError::Invalid(site, _) if site == pc)
        );
    }
}

#[test]
fn a_join_cannot_pick_one_of_two_reaching_t_definitions() {
    let mut ops = DISPATCH;
    // Both paths use the same live field, but the taken edge skips the
    // second test and enters BF with the first comparison's T instead.
    ops[2] = I::Bt { disp: 2 };
    check(&ops, FIELD, &[], &[]).unwrap();
    assert_eq!(
        failure(check(&ops, FIELD, &[], &[ROUTES])),
        RouteError::Invalid(12, "no unique reaching comparison")
    );
}

#[test]
fn declarations_must_bind_unique_reads_updates_ranges_and_owned_stops() {
    for route in [
        FieldRoutes {
            input: FieldInput::Updated(0),
            ..ROUTES
        },
        FieldRoutes {
            input: FieldInput::Loaded(2),
            ..ROUTES
        },
        FieldRoutes {
            cases: &[],
            ..ROUTES
        },
        FieldRoutes {
            cases: &[(2..=3, 14), (3..=4, 16)],
            ..ROUTES
        },
        FieldRoutes {
            cases: &[(0..=u32::MAX, 14)],
            ..ROUTES
        },
        FieldRoutes {
            otherwise: 8,
            ..ROUTES
        },
        FieldRoutes {
            otherwise: 0,
            ..ROUTES
        },
        FieldRoutes {
            otherwise: 24,
            ..ROUTES
        },
    ] {
        assert!(matches!(
            failure(check(&DISPATCH, FIELD, &[], &[route])),
            RouteError::Invalid(..)
        ));
    }
    assert!(matches!(
        failure(check(&DISPATCH, FIELD, &[], &[ROUTES, ROUTES])),
        RouteError::Invalid(..)
    ));
    let f = Function::external(0, Contract::default()).with_field_routes(&[ROUTES]);
    let body = Function::new(8, &[(8, I::Rts), (10, I::Nop)], Contract::default());
    assert!(matches!(
        verify_sh4_with_literals(&[body, f], MODE, 4, &[], |_| false),
        Err(Error::Contract(0))
    ));
}

const UPDATE: FieldUpdate = FieldUpdate {
    load: 2,
    store: 8,
    delta: 1,
};
const READ: FieldRead<'_, L> = FieldRead {
    site: 2,
    uses: &[4],
    destination: reg(R::R3),
    ..FIELD
};
const OPS: [I; 10] = [
    I::MovImm { rn: R::R2, imm: 12 },
    I::MovLLoad {
        rm: R::R4,
        rn: R::R3,
    },
    I::AddImm { rn: R::R3, imm: 1 },
    I::CmpGe {
        rn: R::R3,
        rm: R::R2,
    },
    I::MovLStore {
        rm: R::R3,
        rn: R::R4,
    },
    I::Nop,
    I::Bt { disp: 0 },
    I::Nop,
    I::Rts,
    I::Nop,
];
const POS: u32 = i32::MAX as u32;

fn updated(ops: &[I], range: RangeInclusive<u32>) -> Result<Proof, Failure> {
    check(
        ops,
        READ,
        &[UPDATE],
        &[FieldRoutes {
            input: FieldInput::Updated(2),
            cases: &[(range, 16)],
            otherwise: 14,
        }],
    )
}

#[test]
fn compare_before_store_uses_the_updated_word_and_live_t() {
    updated(&OPS, 12..=POS).unwrap();
    for (i, op, witness) in [
        (
            3,
            I::CmpGt {
                rn: R::R3,
                rm: R::R2,
            },
            12,
        ),
        (
            3,
            I::CmpHs {
                rn: R::R3,
                rm: R::R2,
            },
            1 << 31,
        ),
        (0, I::MovImm { rn: R::R2, imm: 13 }, 12),
        (6, I::Bf { disp: 0 }, 0),
    ] {
        let mut ops = OPS;
        ops[i] = op;
        check(&ops, READ, &[UPDATE], &[]).unwrap();
        assert!(
            matches!(failure(updated(&ops, 12..=POS)), RouteError::Mismatch(2, word, _, _) if word == witness)
        );
    }
}

#[test]
fn signed_unsigned_and_swapped_operands_partition_both_sides_of_equality() {
    for (op, range) in [
        (
            I::CmpEq {
                rn: R::R3,
                rm: R::R2,
            },
            12..=12,
        ),
        (
            I::CmpGt {
                rn: R::R3,
                rm: R::R2,
            },
            13..=POS,
        ),
        (
            I::CmpHi {
                rn: R::R3,
                rm: R::R2,
            },
            13..=u32::MAX,
        ),
        (
            I::CmpHs {
                rn: R::R3,
                rm: R::R2,
            },
            12..=u32::MAX,
        ),
        (
            I::CmpHi {
                rn: R::R2,
                rm: R::R3,
            },
            0..=11,
        ),
        (I::CmpPl { rn: R::R3 }, 1..=POS),
        (I::CmpPz { rn: R::R3 }, 0..=POS),
    ] {
        let mut ops = OPS;
        ops[3] = op;
        updated(&ops, range).unwrap();
    }
}

#[test]
fn unknown_threshold_early_comparison_flag_and_register_overwrites_fail() {
    for (i, op) in [
        (0, I::Nop),
        (5, I::Shll { rn: R::R1 }),
        (5, I::MovImm { rn: R::R3, imm: 0 }),
        (
            5,
            I::MovLStore {
                rm: R::R2,
                rn: R::R4,
            },
        ),
    ] {
        let mut ops = OPS;
        ops[i] = op;
        check(&ops, READ, &[UPDATE], &[]).unwrap();
        assert!(matches!(
            failure(updated(&ops, 12..=POS)),
            RouteError::Invalid(..)
        ));
    }
    let mut ops = OPS;
    ops.swap(2, 3);
    check(&ops, READ, &[UPDATE], &[]).unwrap();
    assert!(matches!(
        failure(updated(&ops, 12..=POS)),
        RouteError::Invalid(4, _)
    ));
}

#[test]
fn threshold_must_still_be_constant_after_all_incoming_paths_join() {
    // One arm changes the bound. The branch itself uses the incoming T
    // before the load, outside the decision being checked.
    let mut ops = vec![OPS[0], I::Bt { disp: 0 }, I::MovImm { rn: R::R2, imm: 11 }];
    ops.extend(&OPS[1..]);
    let read = FieldRead {
        site: 6,
        uses: &[8],
        ..READ
    };
    let updates = [FieldUpdate {
        load: 6,
        store: 12,
        ..UPDATE
    }];
    let routes = [FieldRoutes {
        input: FieldInput::Updated(6),
        cases: &[(12..=POS, 20)],
        otherwise: 18,
    }];
    check(&ops, read, &updates, &[]).unwrap();
    assert!(matches!(
        failure(check(&ops, read, &updates, &routes)),
        RouteError::Invalid(10, _)
    ));
    ops[2] = OPS[0];
    check(&ops, read, &updates, &routes).unwrap();
}

#[test]
fn sh2_tests_share_the_proof_even_with_an_unordered_inventory() {
    use sh2::{Instruction as H, Location::Register as Reg, Register as S};
    let code = [
        (4, H::Bf { disp: 0 }),
        (
            0,
            H::MovLLoad {
                rm: S::R4,
                rn: S::R0,
            },
        ),
        (2, H::CmpEqImm { imm: 0 }),
        (8, H::Rts),
        (6, H::Nop),
        (10, H::Nop),
    ];
    let fields = [FieldRead {
        site: 0,
        base: Reg(S::R4),
        offset: 0,
        destination: Reg(S::R0),
        uses: &[2],
    }];
    let routes = [FieldRoutes {
        input: FieldInput::Loaded(0),
        cases: &[(0..=0, 6)],
        otherwise: 8,
    }];
    let f = Function::new(0, &code, Contract::default())
        .with_field_reads(&fields)
        .with_field_routes(&routes);
    verify_sh2(&[f], 4, |_| false).unwrap();
}
