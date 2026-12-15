use program_analysis::{
    calls::sm83::{Call, Contract, Error, Origin as O, Proof, verify_with_writes},
    writes::{Error as WriteError, RequiredWrites},
};
use sm83::{ByteOperand as B, ByteRegister as R, Condition, Instruction as I, RestartVector};

#[test]
fn a_possible_write_is_neither_missing_everywhere_nor_guaranteed() {
    let plan = [(0x10, 1), (0x14, 0)];
    let empty = RequiredWrites::new(&plan).unwrap();
    let mut left = empty.clone();
    left.record(0x14, 0).unwrap();
    let mut joined = left.join(&empty).unwrap();
    assert!(!joined.is_untouched());
    assert_eq!(left.join(&joined), Some(joined.clone()));
    assert_eq!(joined.record(0x14, 0), Err(WriteError::Repeated(0x14)));
    joined.record(0x10, 1).unwrap();
    assert_eq!(joined.complete(), Err(WriteError::Missing(0x14)));
    assert_eq!(joined.record(0x18, 3), Err(WriteError::Unexpected(0x18)));
    let other = RequiredWrites::new(&[(0x10, 2), (0x14, 0)]).unwrap();
    assert!(left.join(&other).is_none());
    assert_eq!(left.record(0x10, 2), Err(WriteError::Value(0x10, 1, 2)));
    assert_eq!(
        RequiredWrites::new(&[(0x10, 1), (0x10, 1)]),
        Err(WriteError::Duplicate(0x10))
    );
}

fn run(ops: &[I], outputs: &[(u16, O)], calls: &[Call]) -> Result<Proof, Error> {
    let mut pc = 0x4000;
    let code: Vec<_> = ops
        .iter()
        .map(|&op| {
            let at = pc;
            pc += op.encoded_len() as u16;
            (at, op)
        })
        .collect();
    verify_with_writes(
        &code,
        0x4000,
        &Contract {
            stack_bytes: 2,
            return_offset: Some(0),
            calls,
            ..Contract::default()
        },
        outputs,
        |_, _| false,
    )
}

#[test]
fn exclusive_stores_are_allowed_but_a_bypass_or_a_second_store_is_not() {
    let outputs = [(0xc000, O::Constant(1))];
    let mut code = [
        I::Load8Immediate(B::A, 1),
        I::JumpIf(Condition::Z, 0x400b),
        I::LoadAddressFromA(0xc000),
        I::Jump(0x400e),
        I::LoadAddressFromA(0xc000),
        I::Return,
    ];
    run(&code, &outputs, &[]).unwrap();
    for i in [2, 4] {
        let mut bad = code;
        bad[i] = I::LoadAFromAddress(0xc000);
        let error = run(&bad, &outputs, &[]).unwrap_err().to_string();
        assert!(
            error.contains("missing required write to 0xC000"),
            "{error}"
        );
    }
    code[3] = I::Jump(0x400b);
    let error = run(&code, &outputs, &[]).unwrap_err().to_string();
    assert!(error.contains("repeated write"), "{error}");
}

#[test]
fn every_exit_including_a_conditional_ret_and_a_continuation_checks_its_outputs() {
    let store = I::LoadAddressFromA(0xc000);
    let ret = I::ReturnIf(Condition::C);
    let outputs = [(0xc000, O::Input(R::A))];
    run(&[store, ret, I::Return], &outputs, &[]).unwrap();
    assert!(run(&[ret, store, I::Return], &outputs, &[]).is_err());
    assert!(
        run(
            &[store, I::JumpIf(Condition::Z, 0x4000), I::Return],
            &outputs,
            &[]
        )
        .is_err()
    );
    let check = |target| {
        verify_with_writes(
            &[(0x4000, I::JumpIf(Condition::C, target)), (0x4003, store)],
            0x4000,
            &Contract {
                continuations: &[0x4006],
                ..Contract::default()
            },
            &outputs,
            |_, _| false,
        )
    };
    check(0x4003).unwrap();
    assert!(check(0x4006).is_err());
}

#[test]
fn match_both_high_page_encodings_and_reject_partial_aliases() {
    let outputs = [(0xff80, O::Input(R::A))];
    for op in [I::LoadHighAddressFromA(0x80), I::LoadAddressFromA(0xff80)] {
        run(&[op, I::Return], &outputs, &[]).unwrap();
    }
    for op in [I::LoadHighAddressCFromA, I::LoadHighAddressFromA(0x81)] {
        assert!(run(&[op, I::Return], &outputs, &[]).is_err());
    }
    for start in [0xff7f, 0xff80] {
        // Even a grant for other bytes cannot admit a word overlapping
        // a required byte that was already initialized correctly.
        let code = [
            (0x4000, I::LoadHighAddressFromA(0x80)),
            (0x4002, I::LoadAddressFromSp(start)),
            (0x4005, I::Jump(0x5000)),
        ];
        let err = verify_with_writes(
            &code,
            0x4000,
            &Contract {
                continuations: &[0x5000],
                ..Contract::default()
            },
            &outputs,
            |_, _| true,
        )
        .unwrap_err();
        assert!(err.to_string().contains("0xFF80"), "{err}");
    }
}

#[test]
fn check_a_call_result_and_a_constant_even_when_both_destinations_are_permitted() {
    let outputs = [(0xc000, O::Constant(1)), (0xc001, O::Result(0x4000, R::D))];
    let calls = [Call {
        site: 0x4000,
        target: 0,
        stack_results: 0,
    }];
    let code = [
        I::Restart(RestartVector::H00),
        I::Load8Immediate(B::A, 1),
        I::LoadAddressFromA(0xc000),
        I::Load8(B::A, B::D),
        I::LoadAddressFromA(0xc001),
        I::Return,
    ];
    run(&code, &outputs, &calls).unwrap();
    for (i, wrong) in [
        (1, I::Load8Immediate(B::A, 0)),
        (3, I::Load8(B::A, B::E)),
        (4, I::LoadAddressFromA(0xc000)),
        (4, I::LoadAddressFromA(0xc002)),
    ] {
        let mut mutated = code;
        mutated[i] = wrong;
        assert!(run(&mutated, &outputs, &calls).is_err(), "{wrong:?}");
    }
    let mut reordered = code;
    reordered[1..5].rotate_left(2);
    run(&reordered, &outputs, &calls).unwrap();
}

#[test]
fn an_unknown_call_or_lost_value_cannot_establish_a_required_output() {
    let store = I::LoadAddressFromA(0xc000);
    let outputs = [(0xc000, O::Input(R::A))];
    let calls = [Call {
        site: 0x4003,
        target: 0x50,
        stack_results: 0,
    }];
    let error = run(&[store, I::Call(0x50), I::Return], &outputs, &calls).unwrap_err();
    assert!(error.to_string().contains("call after required write"));
    assert!(
        run(
            &[I::Load8(B::A, B::IndirectHl), store, I::Return],
            &outputs,
            &[]
        )
        .is_err()
    );
    assert!(run(&[store, I::Return], &[outputs[0], outputs[0]], &[]).is_err());
}
