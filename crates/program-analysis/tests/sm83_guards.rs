use program_analysis::calls::sm83::{Contract, GuardError, Origin, Proof, verify};
use sm83::{AluOperation::Cp, ByteOperand as Op, ByteRegister, Condition::*, Instruction::*};

const A: Origin = Origin::Input(ByteRegister::A);

fn checked(code: &[(u16, sm83::Instruction)], exits: &[u16]) -> Proof {
    verify(
        code,
        code[0].0,
        &Contract {
            continuations: exits,
            ..Default::default()
        },
        |_, _| false,
    )
    .unwrap()
}

#[test]
fn routes_include_both_unsigned_boundaries_and_all_other_bytes() {
    let p = checked(
        &[
            (0, Load8(Op::B, Op::A)),
            (1, AluImmediate(Cp, 0x40)),
            (3, JumpRelativeIf(C, 11)),
            (5, AluImmediate(Cp, 0x80)),
            (7, JumpIf(Nc, 16)),
        ],
        &[10, 16],
    );
    for n in 0..=u8::MAX {
        let route = |a| if (0x40..0x80).contains(&a) { 10 } else { 16 };
        assert!(matches!(
            p.verify_byte_routes(0..10, A, |a| if n == a { 17 } else { route(a) }),
            Err(GuardError::Route(_, x, 17, actual)) if x == n && actual == route(n)
        ));
    }
    p.verify_byte_routes(
        0..10,
        A,
        |a| if (0x40..0x80).contains(&a) { 10 } else { 16 },
    )
    .unwrap();
}

#[test]
fn meaning_survives_swapping_the_two_arms_and_inverting_the_test() {
    for (cc, then, otherwise) in [(Nz, 8, 16), (Z, 16, 8)] {
        let p = checked(
            &[
                (0, AluImmediate(Cp, 5)),
                (2, JumpIf(cc, then)),
                (5, Jump(otherwise)),
            ],
            &[8, 16],
        );
        p.verify_byte_routes(0..8, A, |a| if a == 5 { 16 } else { 8 })
            .unwrap();
        assert!(matches!(
            p.verify_byte_routes(0..8, A, |a| if a == 5 { 8 } else { 16 }),
            Err(GuardError::Route(..))
        ));
    }
}

#[test]
fn forward_jump_and_back_to_reader_are_distinct_from_an_internal_cycle() {
    let p = checked(
        &[
            (0, Nop),
            (1, AluImmediate(Cp, 0)),
            (3, JumpRelativeIf(Z, 2)),
            (5, JumpRelative(-7)),
            (7, Nop),
        ],
        &[8],
    );
    p.verify_byte_routes(1..8, A, |a| if a == 0 { 8 } else { 0 })
        .unwrap();
    assert!(matches!(
        p.verify_byte_routes(0..8, A, |_| 8),
        Err(GuardError::Invalid(5, _))
    ));
    assert!(
        p.verify_byte_routes(1..8, Origin::Input(ByteRegister::B), |_| 8)
            .is_err()
    );
    assert!(p.verify_byte_routes(1..6, A, |_| 8).is_err());
    assert!(p.verify_byte_routes(7..7, A, |_| 7).is_err());
}

#[test]
fn unknown_flags_side_entries_and_changes_of_operand_fail_closed() {
    let stale = checked(&[(0, AluImmediate(Cp, 3)), (2, JumpIf(Z, 8))], &[5, 8]);
    assert!(matches!(
        stale.verify_byte_routes(2..5, A, |_| 5),
        Err(GuardError::Invalid(2, _))
    ));
    let side = checked(
        &[
            (0, JumpIf(C, 5)),
            (3, AluImmediate(Cp, 3)),
            (5, JumpIf(Z, 8)),
        ],
        &[8],
    );
    assert!(matches!(
        side.verify_byte_routes(3..8, A, |_| 8),
        Err(GuardError::Invalid(0, _))
    ));
    for op in [
        Increment8(Op::B),
        Load8(Op::A, Op::B),
        Load8(Op::B, Op::IndirectHl),
    ] {
        let p = checked(
            &[(0, AluImmediate(Cp, 1)), (2, op), (3, JumpIf(Z, 6))],
            &[6],
        );
        assert!(matches!(
            p.verify_byte_routes(0..6, A, |_| 6),
            Err(GuardError::Invalid(2, _))
        ));
    }
    let join = checked(
        &[
            (0, AluImmediate(Cp, 1)),
            (2, JumpIf(C, 7)),
            (5, AluImmediate(Cp, 2)),
            (7, JumpIf(Z, 12)),
        ],
        &[10, 12],
    );
    assert!(matches!(
        join.verify_byte_routes(0..10, A, |_| 12),
        Err(GuardError::Invalid(7, _))
    ));
}
