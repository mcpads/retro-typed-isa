use program_analysis::{calls::*, writes::Error as WriteError};
use sh4::{
    FloatRegister, FpscrState, FpuPrecision, FpuTransferSize, Instruction as I, Instruction::*,
    Location, Register as R,
};

const MODE: FpscrState = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);

fn lane(i: u8) -> FloatRegister {
    FloatRegister::new(i).unwrap()
}

fn program() -> [I; 18] {
    [
        StsLPr { rn: R::R15 },
        Nop,
        MovBLoad {
            rm: R::R1,
            rn: R::R5,
        },
        MovWLoad {
            rm: R::R2,
            rn: R::R6,
        },
        MovLLoad {
            rm: R::R3,
            rn: R::R2,
        },
        AddImm { rn: R::R2, imm: -7 },
        LdsFpul { rm: R::R2 },
        Float { frn: lane(1) },
        Fmov {
            frm: lane(1),
            frn: lane(3),
        },
        MovReg {
            rm: R::R4,
            rn: R::R1,
        },
        AddImm { rn: R::R1, imm: 8 },
        FmovStore {
            frm: lane(3),
            rn: R::R1,
        },
        Nop,
        Bsr { disp: 49 },
        MovReg {
            rm: R::R6,
            rn: R::R7,
        },
        LdsLPr { rm: R::R15 },
        Rts,
        Nop,
    ]
}

const VALUE: Sh4Integer = Sh4Integer {
    input: Sh4Input::Word32(8),
    addend: -7,
};
const CLAIM: Sh4CallSetup<'static> = Sh4CallSetup {
    first: 4,
    call: 26,
    arguments: &[
        (
            R::R4,
            Sh4Integer {
                input: Sh4Input::Entry(R::R4),
                addend: 0,
            },
        ),
        (
            R::R5,
            Sh4Integer {
                input: Sh4Input::Signed8(4),
                addend: 0,
            },
        ),
        (
            R::R7,
            Sh4Integer {
                input: Sh4Input::Signed16(6),
                addend: 0,
            },
        ),
    ],
    float_fields: &[((R::R4, 8), VALUE)],
};

fn check(
    ops: &[I],
    mode: FpscrState,
    claims: &[Sh4CallSetup<'_>],
) -> Result<Proof, Error<sh4::SemanticError, Location>> {
    let code: Vec<_> = ops
        .iter()
        .enumerate()
        .map(|(i, &op)| (2 * i as u32, op))
        .collect();
    let defs = [
        Function::new(0, &code, Contract::default()),
        Function::external(0x80, Contract::default()),
    ];
    verify_sh4_call_setups(&defs, mode, 4, &[], claims, |_| true)
}

fn rejected(index: usize, replacement: I) -> SetupError {
    let mut code = program();
    assert_ne!(code[index], replacement);
    code[index] = replacement;
    match check(&code, MODE, &[CLAIM]) {
        Err(Error::Setup(failure)) => failure,
        other => panic!("{index} {replacement:?}: {other:?}"),
    }
}

#[test]
fn links_the_call_after_its_slot_to_signed_loads_and_a_converted_word() {
    let proof = check(&program(), MODE, &[CLAIM]).unwrap();
    assert_eq!(
        proof.calls(0).unwrap(),
        &[Call {
            site: 26,
            depth: 4,
            target: 0x80
        }]
    );
    for (index, op, r) in [
        (
            2,
            MovWLoad {
                rm: R::R1,
                rn: R::R5,
            },
            R::R5,
        ),
        (
            12,
            ExtuB {
                rm: R::R5,
                rn: R::R5,
            },
            R::R5,
        ),
        (
            12,
            MovReg {
                rm: R::R6,
                rn: R::R5,
            },
            R::R5,
        ),
        (12, AddImm { rn: R::R4, imm: 4 }, R::R4),
        (14, Nop, R::R7),
        (
            14,
            MovReg {
                rm: R::R5,
                rn: R::R7,
            },
            R::R7,
        ),
    ] {
        assert!(matches!(rejected(index, op), SetupError::Argument(26, reg, ..) if reg == r));
    }
    // A required store can itself occupy the slot if the arguments are ready.
    let mut slots = program();
    slots.swap(11, 14);
    check(&slots, MODE, &[CLAIM]).unwrap();
}

#[test]
fn diagnostics_identify_load_pcs_registers_and_offsets_on_one_line() {
    let arg = rejected(
        14,
        MovReg {
            rm: R::R5,
            rn: R::R7,
        },
    );
    assert_eq!(
        arg.to_string(),
        "SH-4 call at 0x0000001a: R7 expected MOV.W at 0x00000006, found MOV.B at 0x00000004"
    );
    let field = rejected(5, AddImm { rn: R::R2, imm: -8 });
    assert_eq!(
        field.to_string(),
        "SH-4 setup at 0x00000016: entry R4+0x8 expected FLOAT(MOV.L at 0x00000008 -7), found FLOAT(MOV.L at 0x00000008 -8)"
    );
    assert!(rejected(14, Nop).to_string().ends_with("found entry R7"));
    assert!(
        rejected(
            12,
            ExtuB {
                rm: R::R5,
                rn: R::R5
            }
        )
        .to_string()
        .ends_with("found unknown")
    );
}

#[test]
fn a_correct_address_alone_cannot_satisfy_a_conversion_obligation() {
    for (index, op) in [
        (
            4,
            MovWLoad {
                rm: R::R3,
                rn: R::R2,
            },
        ),
        (5, AddImm { rn: R::R2, imm: -8 }),
        (6, LdsFpul { rm: R::R6 }),
    ] {
        assert!(matches!(
            rejected(index, op),
            SetupError::Field(22, WriteError::Value(_, VALUE, _))
        ));
    }
    for (index, op) in [
        (6, Nop),
        (7, Fldi0 { frn: lane(1) }),
        (8, Fldi1 { frn: lane(3) }),
        (
            11,
            FmovStore {
                frm: lane(0),
                rn: R::R1,
            },
        ),
        (
            11,
            MovLStore {
                rm: R::R2,
                rn: R::R1,
            },
        ),
    ] {
        assert!(matches!(rejected(index, op), SetupError::Invalid(22, _)));
    }
    assert!(matches!(
        rejected(11, Nop),
        SetupError::Field(26, WriteError::Missing(_))
    ));
    assert!(matches!(
        rejected(12, program()[11]),
        SetupError::Field(24, WriteError::Repeated(_))
    ));
    assert!(matches!(
        rejected(10, AddImm { rn: R::R1, imm: 12 }),
        SetupError::Field(22, WriteError::Unexpected((R::R4, 12)))
    ));
}

#[test]
fn control_flow_may_not_bypass_a_load_or_enter_another_setup() {
    assert!(matches!(
        rejected(1, Bt { disp: 0 }),
        SetupError::Invalid(6, "side entry into call setup")
    ));
    assert!(matches!(
        rejected(12, Bt { disp: -12 }),
        SetupError::Invalid(24, _)
    ));
    let code = program();
    let pair = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Pair);
    let double = FpscrState::new(FpuPrecision::Double, FpuTransferSize::Single);
    for mode in [double, pair] {
        assert!(matches!(
            check(&code, mode, &[CLAIM]),
            Err(Error::Setup(SetupError::Configuration))
        ));
    }
    assert!(check(&code, MODE, &[]).is_err());
    assert!(check(&code, MODE, &[CLAIM, CLAIM]).is_err());
    let arg = CLAIM.arguments[0];
    for claim in [
        Sh4CallSetup { first: 5, ..CLAIM },
        Sh4CallSetup { first: 6, ..CLAIM },
        Sh4CallSetup { call: 24, ..CLAIM },
        Sh4CallSetup { first: 28, ..CLAIM },
        Sh4CallSetup {
            call: u32::MAX - 1,
            ..CLAIM
        },
        Sh4CallSetup {
            arguments: &[],
            float_fields: &[],
            ..CLAIM
        },
        Sh4CallSetup {
            arguments: &[arg, arg],
            ..CLAIM
        },
        Sh4CallSetup {
            float_fields: &[((R::R4, 8), VALUE); 2],
            ..CLAIM
        },
        Sh4CallSetup {
            float_fields: &[((R::R4, 9), VALUE)],
            ..CLAIM
        },
    ] {
        assert!(
            matches!(check(&code, MODE, &[claim]), Err(Error::Setup(_))),
            "{claim:?}"
        );
    }
}

#[test]
fn setups_are_independent_even_when_two_calls_have_the_same_target() {
    let mut code = [
        StsLPr { rn: R::R15 },
        MovBLoad {
            rm: R::R1,
            rn: R::R5,
        },
        Bsr { disp: 60 },
        Nop,
        MovBLoad {
            rm: R::R1,
            rn: R::R5,
        },
        Bsr { disp: 57 },
        Nop,
        LdsLPr { rm: R::R15 },
        Rts,
        Nop,
    ];
    let first = Sh4CallSetup {
        first: 2,
        call: 4,
        arguments: &[(R::R5, Sh4Input::Signed8(2).into())],
        float_fields: &[],
    };
    let second = Sh4CallSetup {
        first: 8,
        call: 10,
        arguments: &[(R::R5, Sh4Input::Signed8(8).into())],
        float_fields: &[],
    };
    check(&code, MODE, &[second, first]).unwrap();
    // A later visit to the same callee cannot reuse the first load.
    code[4] = Nop;
    let stale = Sh4CallSetup {
        arguments: first.arguments,
        ..second
    };
    assert!(matches!(
        check(&code, MODE, &[first, stale]),
        Err(Error::Setup(SetupError::Argument(10, R::R5, _, None)))
    ));
}

#[test]
fn entry_origin_must_hold_after_all_arrivals_have_joined() {
    let mut code = [
        StsLPr { rn: R::R15 },
        Bt { disp: 0 },
        Nop,
        Bsr { disp: 59 },
        Nop,
        LdsLPr { rm: R::R15 },
        Rts,
        Nop,
    ];
    let claim = Sh4CallSetup {
        first: 6,
        call: 6,
        arguments: &[(R::R4, Sh4Input::Entry(R::R4).into())],
        float_fields: &[],
    };
    check(&code, MODE, &[claim]).unwrap();
    code[2] = MovReg {
        rm: R::R3,
        rn: R::R4,
    };
    assert!(matches!(
        check(&code, MODE, &[claim]),
        Err(Error::Setup(SetupError::Argument(6, R::R4, _, None)))
    ));
}
