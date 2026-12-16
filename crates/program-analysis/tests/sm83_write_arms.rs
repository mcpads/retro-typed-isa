use program_analysis::calls::sm83::{
    Call, Contract, Error, Origin as O, Proof, WriteArm, verify_with_write_arms,
};
use sm83::{ByteOperand as B, ByteRegister as R, Condition::Z, Instruction as I, Register16::Hl};

const OUTPUT: u16 = 0xc401;
const STORE: I = I::LoadAddressFromA(OUTPUT);
const LEFT: WriteArm<'_> = WriteArm {
    entry: 3,
    outputs: &[(OUTPUT, O::Input(R::A))],
    registers: &[(R::A, O::Input(R::A))],
    hl_delta: Some(0),
};
const RIGHT: WriteArm<'_> = WriteArm {
    entry: 7,
    outputs: &[(OUTPUT, O::Input(R::B))],
    registers: &[(R::A, O::Input(R::B))],
    hl_delta: Some(-1),
};
const FORK: [(u16, I); 7] = [
    (0, I::JumpIf(Z, 7)),
    (3, I::Nop),
    (4, I::Jump(9)),
    (7, I::Load8(B::A, B::B)),
    (8, I::Decrement16(Hl)),
    (9, STORE),
    (12, I::Nop),
];

fn check(code: &[(u16, I)], arms: &[WriteArm<'_>]) -> Result<Proof, Error> {
    verify_with_write_arms(
        code,
        code[0].0,
        &Contract {
            continuations: &[13],
            ..Default::default()
        },
        arms,
        |_, _| true,
    )
}

#[test]
fn a_shared_store_needs_distinct_origins_even_after_the_join() {
    let proof = check(&FORK, &[RIGHT, LEFT]).unwrap();
    for at in [9, 13] {
        assert_eq!(proof.before(at).unwrap().register(R::A), None);
    }
    let mut bad = FORK;
    bad[3].1 = I::Load8(B::A, B::C);
    assert!(check(&bad, &[LEFT, RIGHT]).is_err());
    let mut missing = FORK;
    missing[2].1 = I::Jump(12);
    let err = check(&missing, &[LEFT, RIGHT]).unwrap_err();
    assert!(err.to_string().contains("missing required write"), "{err}");
    let mut clobber = FORK;
    clobber[6].1 = I::Load8(B::A, B::D);
    assert!(check(&clobber, &[LEFT, RIGHT]).is_err());
}

#[test]
fn cursor_must_have_the_declared_net_change_on_every_arrival() {
    let mut code = FORK;
    for op in [I::Nop, I::Increment16(Hl), I::Load8(B::L, B::A)] {
        code[4].1 = op;
        let err = check(&code, &[LEFT, RIGHT]).unwrap_err();
        assert!(err.to_string().contains("expected HL change"), "{err}");
    }
    let same_arm = [
        (0, I::JumpIf(Z, 4)),
        (3, I::Increment16(Hl)),
        (4, I::Jump(13)),
    ];
    let arm = WriteArm {
        entry: 0,
        outputs: &[],
        ..LEFT
    };
    assert!(check(&same_arm, &[arm]).is_err());
}

#[test]
fn selection_is_mandatory_exclusive_and_cannot_be_reused() {
    assert!(matches!(check(&FORK, &[]), Err(Error::Declaration(_))));
    for arm in [
        LEFT,
        WriteArm { entry: 13, ..RIGHT },
        WriteArm {
            entry: 8,
            registers: &[(R::A, O::Flags); 2],
            ..RIGHT
        },
    ] {
        assert!(matches!(
            check(&FORK, &[LEFT, arm]),
            Err(Error::Declaration(_))
        ));
    }
    let empty = WriteArm {
        entry: 3,
        outputs: &[],
        registers: &[],
        hl_delta: None,
    };
    let bypass = [(0, I::JumpIf(Z, 13)), (3, I::Jump(13))];
    assert!(
        check(&bypass, &[empty])
            .unwrap_err()
            .to_string()
            .contains("missing output selection")
    );
    let reenter = [(0, I::Jump(3)), (3, I::JumpIf(Z, 3)), (6, I::Jump(13))];
    assert!(check(&reenter, &[empty]).is_err());
    assert!(check(&FORK, &[LEFT, RIGHT, WriteArm { entry: 9, ..empty }]).is_err());
}

#[test]
fn even_an_explicit_store_permission_cannot_bypass_the_selected_output() {
    let empty = WriteArm {
        entry: 3,
        outputs: &[],
        registers: &[],
        hl_delta: None,
    };
    let before = [(0, STORE), (3, STORE), (6, I::Jump(13))];
    assert!(check(&before, &[LEFT]).is_err());
    let twice = [(3, STORE), (6, STORE), (9, I::Jump(13))];
    assert!(
        check(&twice, &[LEFT])
            .unwrap_err()
            .to_string()
            .contains("repeated write")
    );
    assert!(check(&FORK, &[empty, RIGHT]).is_err());
    let partial = [
        (3, I::LoadAddressFromSp(OUTPUT - 1)),
        (6, STORE),
        (9, I::Jump(13)),
    ];
    assert!(check(&partial, &[LEFT]).is_err());
}

#[test]
fn a_call_must_precede_selection_and_a_conditional_return_checks_its_taken_arm() {
    let c = Contract {
        stack_bytes: 2,
        return_offset: Some(0),
        calls: &[Call {
            site: 0,
            target: 0x1000,
            stack_results: 0,
        }],
        ..Default::default()
    };
    let arm = WriteArm {
        entry: 3,
        outputs: &[(OUTPUT, O::Result(0, R::A))],
        registers: &[],
        hl_delta: None,
    };
    let run = |code: &[(u16, I)], arm| verify_with_write_arms(code, 0, &c, &[arm], |_, _| false);
    let code = [(0, I::Call(0x1000)), (3, STORE), (6, I::Return)];
    run(&code, arm).unwrap();
    assert!(
        run(&code, WriteArm { entry: 0, ..arm })
            .unwrap_err()
            .to_string()
            .contains("call after output selection")
    );
    let early = [
        (0, I::Call(0x1000)),
        (3, I::ReturnIf(Z)),
        (4, STORE),
        (7, I::Return),
    ];
    assert!(run(&early, arm).is_err());
}
