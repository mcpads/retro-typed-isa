//! Decisions over two independent inputs, including a later load on the left.
use program_analysis::calls::*;
use sh4::{FpscrState, FpuPrecision, FpuTransferSize, Instruction as I, Location, Register as R};

const MODE: FpscrState = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);
const CODE: [I; 10] = [
    I::MovWR0LoadIndexed {
        rm: R::R4,
        rn: R::R4,
    },
    I::MovImm { rn: R::R0, imm: 64 },
    I::MovLLoad {
        rm: R::R0,
        rn: R::R0,
    },
    I::CmpGt {
        rm: R::R4,
        rn: R::R0,
    },
    I::Nop,
    I::Bf { disp: 1 }, // 16
    I::Nop,
    I::Nop,
    I::Rts,
    I::Nop,
];
const ORDER: ComparisonRoutes = ComparisonRoutes {
    left: ComparisonLoad::Word32(4),
    right: ComparisonLoad::Signed16(0),
    signed: true,
    less: 16,
    equal: 16,
    greater: 12,
};

fn check(
    code: &[I],
    order: ComparisonRoutes,
) -> Result<Proof, Error<sh4::SemanticError, Location>> {
    let code: Vec<_> = code
        .iter()
        .enumerate()
        .map(|(n, &op)| (2 * n as u32, op))
        .collect();
    let claims = [order];
    let body = Function::new(0, &code, Contract::default()).with_comparison_routes(&claims);
    verify_sh4_with_literals(&[body], MODE, 4, &[], |_| true)
}

#[test]
fn distinguishes_equality_signs_operand_order_and_branch_polarity() {
    check(&CODE, ORDER).unwrap();
    for (i, op, left, right) in [
        (
            3,
            I::CmpGe {
                rm: R::R4,
                rn: R::R0,
            },
            0,
            0,
        ),
        (
            3,
            I::CmpHi {
                rm: R::R4,
                rn: R::R0,
            },
            u32::MAX,
            0,
        ),
        (
            3,
            I::CmpGt {
                rm: R::R0,
                rn: R::R4,
            },
            0,
            1,
        ),
        (5, I::Bt { disp: 1 }, 0, 0),
    ] {
        let mut code = CODE;
        code[i] = op;
        let err = check(&code, ORDER).unwrap_err();
        assert!(
            matches!(err, Error::Route(RouteError::PairMismatch {
            left_load: 4, right_load: 0, left: a, right: b, expected: 16, actual: 12
        }) if (a,b) == (left,right)),
            "{err:?}"
        );
    }
    let mut reversed = CODE;
    reversed[3] = I::CmpGe {
        rm: R::R0,
        rn: R::R4,
    };
    reversed[5] = I::Bt { disp: 1 };
    check(&reversed, ORDER).unwrap();
}

#[test]
fn requires_both_loads_on_every_arrival_and_an_unmodified_test() {
    for (index, wrong) in [
        (
            0,
            I::MovLLoad {
                rm: R::R4,
                rn: R::R4,
            },
        ),
        (1, I::MovImm { rn: R::R4, imm: 3 }),
        (1, I::Bt { disp: 0 }), // skips the later load
        (
            2,
            I::MovWLoad {
                rm: R::R0,
                rn: R::R0,
            },
        ),
        (
            2,
            I::MovLLoad {
                rm: R::R0,
                rn: R::R4,
            },
        ),
        (
            3,
            I::CmpGt {
                rm: R::R2,
                rn: R::R0,
            },
        ),
        (3, I::CmpEqImm { imm: 0 }),
        (4, I::MovImm { rn: R::R0, imm: 1 }),
        (
            4,
            I::MovLStore {
                rm: R::R3,
                rn: R::R5,
            },
        ),
        (4, I::SetT),
        (5, I::Bf { disp: -5 }),
        (6, I::Bt { disp: -7 }), // a stop re-enters at PC 2
    ] {
        let mut code = CODE;
        code[index] = wrong;
        let error = check(&code, ORDER).unwrap_err();
        assert!(
            matches!(error, Error::Route(RouteError::Invalid(..))),
            "{index}: {error:?}"
        );
    }
    for bad in [
        ComparisonRoutes {
            left: ComparisonLoad::Word32(22),
            ..ORDER
        },
        ComparisonRoutes { equal: 2, ..ORDER },
        ComparisonRoutes {
            greater: 18,
            ..ORDER
        },
    ] {
        assert!(matches!(
            check(&CODE, bad),
            Err(Error::Route(RouteError::Invalid(..)))
        ));
    }
}

#[test]
fn sh2_can_partition_three_unsigned_outcomes_and_use_the_reverse_order() {
    use sh2::{Instruction as H, Register as G};
    let code = [
        (
            0,
            H::MovLDispLoad {
                rm: G::R4,
                rn: G::R2,
                disp: 1,
            },
        ),
        (
            2,
            H::MovWLoad {
                rm: G::R5,
                rn: G::R3,
            },
        ),
        (
            4,
            H::CmpEq {
                rn: G::R2,
                rm: G::R3,
            },
        ),
        (6, H::Bt { disp: 2 }), // 14, equal
        (
            8,
            H::CmpHi {
                rn: G::R3,
                rm: G::R2,
            },
        ),
        (10, H::Bt { disp: 1 }), // 16, R3 > R2
        (12, H::Nop),
        (14, H::Nop),
        (16, H::Rts),
        (18, H::Nop),
    ];
    let run = |signed| {
        let routes = [ComparisonRoutes {
            left: ComparisonLoad::Word32(0),
            right: ComparisonLoad::Signed16(2),
            signed,
            less: 16,
            equal: 14,
            greater: 12,
        }];
        let f = Function::new(0, &code, Contract::default()).with_comparison_routes(&routes);
        verify_sh2(&[f], 4, |_| false)
    };
    run(false).unwrap();
    assert!(matches!(
        run(true),
        Err(Error::Route(RouteError::PairMismatch {
            left: u32::MAX,
            right: 0,
            expected: 16,
            actual: 12,
            ..
        }))
    ));
}
