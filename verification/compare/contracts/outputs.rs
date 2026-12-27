//! Compare observable write obligations with path-by-path store histories.
use super::Rows;
use program_analysis::writes::{Error, RequiredWrites};

fn trace(a: u32, b: u32, c: u32, i: usize, j: usize) -> ([u32; 3], u32) {
    let plan = [(7u8, 31u8), (19, 43)];
    let choices = [(0, 0), (7, 31), (19, 43), (7, 30), (19, 44), (91, 31)];
    let path = |mask: u32| {
        let mut s = RequiredWrites::new(&plan).unwrap();
        for (n, &(k, v)) in plan.iter().enumerate() {
            if mask & (1 << n) != 0 {
                s.record(k, v).unwrap();
            }
        }
        s
    };
    let (x, y, z) = (path(a), path(b), path(c));
    let mut state = x.join(&y).unwrap().join(&z).unwrap();
    assert_eq!(Some(&state), z.join(&x.join(&y).unwrap()).as_ref());
    assert_eq!(Some(&state), x.join(&y.join(&z).unwrap()).as_ref());
    let different = [(7u8, 31u8), (19, 42)];
    assert!(
        state
            .join(&RequiredWrites::new(&different).unwrap())
            .is_none()
    );
    let mut result = [
        u32::from(state.is_untouched()),
        u32::from(state.complete().is_ok()),
        0,
    ];
    for (k, v) in [choices[i], choices[j]] {
        if k == 0 {
            continue;
        }
        let diagnostic = match state.record(k, v) {
            Ok(()) => continue,
            Err(Error::Unexpected(key)) if key == k => 2,
            Err(Error::Repeated(key)) if key == k => 3,
            Err(Error::Value(key, expected, actual))
                if key == k && actual == v && plan.contains(&(k, expected)) =>
            {
                4
            }
            err => panic!("unexpected store outcome {err:?}"),
        };
        return (result, diagnostic);
    }
    let diagnostic = match state.complete() {
        Ok(()) => {
            result[2] = 1;
            0
        }
        Err(Error::Missing(_)) => 1,
        err => panic!("unexpected completion error {err:?}"),
    };
    (result, diagnostic)
}

// Both arms reach the same handoff. The loads establish A independently,
// so a bypass cannot accidentally inherit another arm's value.
fn sm83_store(a: u8, b: u8, c: u8) -> bool {
    use program_analysis::calls::sm83::{
        Contract, Error as FrameError, Origin, Violation, verify_with_writes,
    };
    use sm83::{ByteOperand, Condition, Instruction::*};
    use typed_isa_core::PathError;
    let load = |n| Load8Immediate(ByteOperand::A, n);
    let store = |n| {
        if n == 0 {
            Nop
        } else {
            LoadAddressFromA(0xc000)
        }
    };
    let mut pc = 0x4000;
    let mut code = [
        JumpIf(Condition::Z, 0),
        load(a),
        store(a),
        Jump(0),
        load(b),
        store(b),
        load(c),
        store(c),
        Return,
    ]
    .map(|op| {
        let at = pc;
        pc += op.encoded_len() as u16;
        (at, op)
    });
    code[0].1 = JumpIf(Condition::Z, code[4].0);
    code[3].1 = Jump(code[6].0);
    let contract = Contract {
        stack_bytes: 2,
        return_offset: Some(0),
        ..Contract::default()
    };
    match verify_with_writes(
        &code,
        0x4000,
        &contract,
        &[(0xc000, Origin::Constant(1))],
        |_, _| false,
    ) {
        Ok(_) => true,
        Err(FrameError::Path(PathError::Rejected(
            _,
            Violation::Write(
                _,
                Error::Missing(0xc000) | Error::Repeated(0xc000) | Error::Value(0xc000, _, _),
            ),
        ))) => false,
        err => panic!("unexpected SM83 result {err:?}"),
    }
}

// Two object fields and three candidate stores, including a BSR slot.
// Check the first failing instruction as well as the field and bits.
fn sh4_init(i: u32, j: u32, a: u32, b: u32, slot: u32) -> Vec<u32> {
    use program_analysis::calls::{
        Contract, Error as CallError, Function, SetupError, Sh4CallSetup, Sh4InitializedCall,
        verify_sh4_initialized_calls,
    };
    use sh4::{FpscrState, FpuPrecision, FpuTransferSize, Instruction::*, Register as R};
    let store = |code| match code {
        0 => Nop,
        1..=4 => MovLDispStore {
            rn: R::R4,
            rm: if matches!(code, 1 | 4) { R::R1 } else { R::R2 },
            disp: if matches!(code, 1 | 3) { 0 } else { 1 },
        },
        _ => unreachable!(),
    };
    let code = [
        StsLPr { rn: R::R15 },
        MovImm {
            rn: R::R1,
            imm: i as i8,
        },
        MovImm {
            rn: R::R2,
            imm: j as i8,
        },
        store(a),
        store(b),
        Bsr { disp: 57 }, // PC + 4 + 2 * 57 = 0x80
        store(slot),
        LdsLPr { rm: R::R15 },
        Rts,
        Nop,
    ]
    .into_iter()
    .enumerate()
    .map(|(index, ins)| (2 * index as u32, ins))
    .collect::<Vec<_>>();
    let functions = [
        Function::new(0, &code, Contract::default()),
        Function::external(0x80, Contract::default()),
    ];
    let claims = [Sh4InitializedCall {
        setup: Sh4CallSetup {
            first: 2,
            call: 10,
            arguments: &[],
            float_fields: &[],
        },
        constant_fields: &[((R::R4, 0), i as i8 as u32), ((R::R4, 4), j as i8 as u32)],
    }];
    let mode = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);
    let check = |allow| verify_sh4_initialized_calls(&functions, mode, 4, &[], &claims, |_| allow);
    match check(true) {
        Ok(_) => {
            assert!(matches!(check(false), Err(CallError::Path { .. })));
            vec![1]
        }
        Err(CallError::Setup(SetupError::Constant(pc, reason))) => match reason {
            Error::Missing((R::R4, k)) => vec![2, pc, k as u32],
            Error::Repeated((R::R4, k)) => vec![3, pc, k as u32],
            Error::Value((R::R4, k), want, got) => vec![4, pc, k as u32, want, got],
            e => panic!("unexpected initialization error {e:?}"),
        },
        result => panic!("unexpected SH-4 call result {result:?}"),
    }
}

pub(super) fn compare(rows: &mut Rows) {
    // Compare every path decision before reporting any priority change.
    let mut diagnostics = Vec::new();
    for a in 0..4 {
        for b in 0..4 {
            for c in 0..4 {
                for i in 0..6 {
                    for j in 0..6 {
                        let inputs = [a, b, c, i as u32, j as u32];
                        let (facts, diagnostic) = trace(a, b, c, i, j);
                        let expected = rows.expected("outputs", &inputs);
                        let [untouched, initial, admitted, code] = expected.as_slice() else {
                            panic!("invalid store expectation {inputs:?}");
                        };
                        assert_eq!(
                            facts,
                            [*untouched, *initial, *admitted],
                            "store admission {inputs:?}"
                        );
                        if diagnostic != *code {
                            diagnostics.push((inputs, diagnostic, *code));
                        }
                    }
                }
            }
        }
    }
    assert!(
        diagnostics.is_empty(),
        "{} store diagnostic differences, first {:?}",
        diagnostics.len(),
        diagnostics.first()
    );
    for a in 0..3 {
        for b in 0..3 {
            for c in 0..3 {
                rows.check(
                    "sm83-store",
                    &[a.into(), b.into(), c.into()],
                    [u32::from(sm83_store(a, b, c))],
                );
            }
        }
    }
    for i in [0, 127, 128, 255] {
        for j in [0, 127, 128, 255] {
            for a in 0..5 {
                for b in 0..5 {
                    for slot in 0..5 {
                        rows.check("sh4-init", &[i, j, a, b, slot], sh4_init(i, j, a, b, slot));
                    }
                }
            }
        }
    }
}
