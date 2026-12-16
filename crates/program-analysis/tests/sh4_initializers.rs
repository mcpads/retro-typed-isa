use program_analysis::{calls::*, writes::Error as Write};
use sh4::{
    FloatLaneBank, FloatRegister, FpscrState, FpuPrecision, FpuTransferSize,
    GeneralRegisterLocation as G, Instruction as I, Instruction::*, Location as L, Register as R,
};

const MODE: FpscrState = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);
const PRESERVED: [L; 3] = [
    L::General(G::Primary(R::R4)),
    L::General(G::Primary(R::R6)),
    L::FloatLane {
        bank: FloatLaneBank::Primary,
        index: 8,
    },
];
const ONE: u32 = 1.0_f32.to_bits();
const SETUP: Sh4CallSetup<'static> = Sh4CallSetup {
    first: 8,
    call: 20,
    arguments: &[],
    float_fields: &[(
        (R::R4, 0),
        Sh4Integer {
            input: Sh4Input::Entry(R::R6),
            addend: 0,
        },
    )],
};
const CLAIM: Sh4InitializedCall<'static> = Sh4InitializedCall {
    setup: SETUP,
    constant_fields: &[((R::R4, 8), u32::MAX), ((R::R4, 4), ONE)],
};
fn lane(i: u8) -> FloatRegister {
    FloatRegister::new(i).unwrap()
}

fn body() -> [I; 15] {
    [
        StsLPr { rn: R::R15 },
        Fldi1 { frn: lane(8) },
        Bsr { disp: 60 }, // 0x80
        Nop,
        MovImm { rn: R::R2, imm: -1 },
        MovLDispStore {
            rn: R::R4,
            rm: R::R2,
            disp: 2,
        },
        MovImm { rn: R::R0, imm: 4 },
        FmovStoreIndexed {
            frm: lane(8),
            rn: R::R4,
        },
        LdsFpul { rm: R::R6 },
        Float { frn: lane(1) },
        Bsr { disp: 84 }, // 0xc0
        FmovStore {
            frm: lane(1),
            rn: R::R4,
        },
        LdsLPr { rm: R::R15 },
        Rts,
        Nop,
    ]
}

fn check(
    ops: &[I],
    preserves: &[L],
    claims: &[Sh4InitializedCall<'_>],
    mode: FpscrState,
    allow: bool,
) -> Result<Proof, Error<sh4::SemanticError, L>> {
    let code: Vec<_> = ops
        .iter()
        .enumerate()
        .map(|(i, &op)| (2 * i as u32, op))
        .collect();
    let defs = [
        Function::new(0, &code, Contract::default()),
        Function::external(
            0x80,
            Contract {
                preserves,
                ..Default::default()
            },
        ),
        Function::external(0xc0, Contract::default()),
    ];
    verify_sh4_initialized_calls(&defs, mode, 4, &[], claims, |_| allow)
}

fn failure(ops: &[I], claim: Sh4InitializedCall<'_>) -> SetupError {
    match check(ops, &PRESERVED, &[claim], MODE, true) {
        Err(Error::Setup(failure)) => failure,
        other => panic!("{other:?}"),
    }
}

#[test]
fn each_required_store_needs_its_own_source_and_the_ordinary_store_policy() {
    check(&body(), &PRESERVED, &[CLAIM], MODE, true).unwrap();
    assert!(matches!(
        check(&body(), &PRESERVED, &[CLAIM], MODE, false),
        Err(Error::Path { .. })
    ));
    let mut ops = body();
    ops[4] = MovImm { rn: R::R2, imm: 0 };
    assert_eq!(
        failure(&ops, CLAIM),
        SetupError::Constant(10, Write::Value((R::R4, 8), u32::MAX, 0))
    );
    ops = body();
    ops[7] = Nop;
    assert_eq!(
        failure(&ops, CLAIM),
        SetupError::Constant(20, Write::Missing((R::R4, 4)))
    );
    ops = body();
    ops[8] = ops[5];
    assert_eq!(
        failure(&ops, CLAIM),
        SetupError::Constant(16, Write::Repeated((R::R4, 8)))
    );
    ops = body();
    ops[11] = Nop;
    assert_eq!(
        failure(&ops, CLAIM),
        SetupError::Field(20, Write::Missing((R::R4, 0)))
    );
    ops = body();
    ops[5] = MovWStore {
        rn: R::R4,
        rm: R::R2,
    };
    assert!(matches!(failure(&ops, CLAIM), SetupError::Invalid(10, _)));
    ops = body();
    ops[5] = MovLDispStore {
        rn: R::R4,
        rm: R::R2,
        disp: 3,
    };
    assert!(matches!(failure(&ops, CLAIM), SetupError::Invalid(10, _)));
}

#[test]
fn constants_must_survive_calls_and_agree_at_joins() {
    assert!(matches!(
        check(&body(), &PRESERVED[..2], &[CLAIM], MODE, true),
        Err(Error::Setup(SetupError::Invalid(
            14,
            "unproved constant field source"
        )))
    ));
    let mut ops = body();
    ops[2] = Bt { disp: 0 }; // skip one assignment
    ops[3] = Fldi1 { frn: lane(8) };
    check(&ops, &PRESERVED, &[CLAIM], MODE, true).unwrap();
    ops[3] = Fldi0 { frn: lane(8) };
    assert_eq!(
        failure(&ops, CLAIM),
        SetupError::Invalid(14, "unproved constant field source")
    );
    ops[2] = Bt { disp: 1 };
    assert_eq!(
        failure(&ops, CLAIM),
        SetupError::Invalid(10, "side entry into call setup")
    );
}

#[test]
fn a_constant_only_setup_checks_the_slot_and_distinguishes_signed_zero() {
    let mut ops = body();
    ops[8] = Fldi0 { frn: lane(1) };
    ops[9] = Nop;
    let check_bits = |bits| {
        let required = [
            CLAIM.constant_fields[0],
            CLAIM.constant_fields[1],
            ((R::R4, 0), bits),
        ];
        let claim = Sh4InitializedCall {
            setup: Sh4CallSetup {
                float_fields: &[],
                ..SETUP
            },
            constant_fields: &required,
        };
        check(&ops, &PRESERVED, &[claim], MODE, true)
    };
    check_bits(0).unwrap();
    assert!(matches!(
        check_bits(0x8000_0000),
        Err(Error::Setup(SetupError::Constant(
            22,
            Write::Value((R::R4, 0), 0x8000_0000, 0)
        )))
    ));
}

#[test]
fn declarations_require_disjoint_keys_aligned_offsets_and_single_lanes() {
    for key in [(R::R4, 0), (R::R4, 3), (R::R15, 4)] {
        assert!(matches!(
            failure(
                &body(),
                Sh4InitializedCall {
                    constant_fields: &[(key, 0)],
                    ..CLAIM
                }
            ),
            SetupError::Invalid(20, _)
        ));
    }
    let field = CLAIM.constant_fields[0];
    assert_eq!(
        failure(
            &body(),
            Sh4InitializedCall {
                constant_fields: &[field, field],
                ..CLAIM
            }
        ),
        SetupError::Constant(8, Write::Duplicate(field.0))
    );
    assert!(matches!(
        check(&body(), &PRESERVED, &[CLAIM, CLAIM], MODE, true),
        Err(Error::Setup(SetupError::Invalid(20, _)))
    ));
    for mode in [
        FpscrState::new(FpuPrecision::Double, FpuTransferSize::Single),
        FpscrState::new(FpuPrecision::Single, FpuTransferSize::Pair),
    ] {
        assert!(matches!(
            check(&body(), &PRESERVED, &[CLAIM], mode, true),
            Err(Error::Setup(SetupError::Configuration))
        ));
    }
}
