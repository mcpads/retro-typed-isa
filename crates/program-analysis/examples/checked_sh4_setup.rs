// R1 points at a signed byte, R3 at an aligned signed halfword.
// The output at entry R4+8 is a four-byte field, disjoint from the stack.
use program_analysis::calls::{
    Contract, Error, Function, SetupError, Sh4CallSetup, Sh4Input, Sh4Integer,
    verify_sh4_call_setups,
};
use sh4::{
    FloatRegister, FpscrState, FpuPrecision, FpuTransferSize, Instruction as I, Register as R,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let lane = FloatRegister::new(2).unwrap();
    let code = [
        (0, I::StsLPr { rn: R::R15 }),
        (
            2,
            I::MovBLoad {
                rm: R::R1,
                rn: R::R2,
            },
        ),
        (
            4,
            I::MovWLoad {
                rm: R::R3,
                rn: R::R3,
            },
        ),
        (6, I::AddImm { rn: R::R3, imm: -2 }),
        (8, I::LdsFpul { rm: R::R3 }),
        (10, I::Float { frn: lane }),
        (12, I::MovImm { rn: R::R0, imm: 8 }),
        (
            14,
            I::FmovStoreIndexed {
                frm: lane,
                rn: R::R4,
            },
        ),
        (16, I::Bsr { disp: 54 }), // 16 + 4 + 2*54 = 0x80
        (
            18,
            I::MovReg {
                rm: R::R2,
                rn: R::R5,
            },
        ), // call slot
        (20, I::LdsLPr { rm: R::R15 }),
        (22, I::Rts),
        (24, I::Nop),
    ];
    let functions = [
        Function::new(0, &code, Contract::default()),
        Function::external(0x80, Contract::default()),
    ];
    let mode = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);
    let args = [
        (R::R4, Sh4Input::Entry(R::R4).into()),
        (R::R5, Sh4Input::Signed8(2).into()),
    ];
    let fields = [(
        (R::R4, 8),
        Sh4Integer {
            input: Sh4Input::Signed16(4),
            addend: -2,
        },
    )];
    let claim = Sh4CallSetup {
        first: 2,
        call: 16,
        arguments: &args,
        float_fields: &fields,
    };
    let check = |setup| verify_sh4_call_setups(&functions, mode, 4, &[], &[setup], |s| s.pc == 14);
    check(claim)?;

    // Substituting the coordinate for the byte is a different argument.
    let wrong = [(R::R5, fields[0].1)];
    let error = check(Sh4CallSetup {
        arguments: &wrong,
        ..claim
    })
    .unwrap_err();
    assert!(matches!(
        error,
        Error::Setup(SetupError::Argument(16, R::R5, ..))
    ));
    println!("{error}");
    Ok(())
}
