// Entry R4 names an aligned output object disjoint from the stack and code.
// The second field is written in the call's delay slot.
use program_analysis::{
    calls::{
        Contract, Error, Function, SetupError, Sh4CallSetup, Sh4InitializedCall,
        verify_sh4_initialized_calls,
    },
    writes,
};
use sh4::{
    FloatRegister, FpscrState, FpuPrecision, FpuTransferSize, Instruction as I, Register as R,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let lane = FloatRegister::new(2).unwrap();
    let code = [
        (0, I::StsLPr { rn: R::R15 }),
        (2, I::MovImm { rn: R::R1, imm: 7 }),
        (
            4,
            I::MovLStore {
                rm: R::R1,
                rn: R::R4,
            },
        ),
        (6, I::Fldi1 { frn: lane }),
        (8, I::MovImm { rn: R::R0, imm: 4 }),
        (10, I::Bsr { disp: 57 }), // target 0x80
        (
            12,
            I::FmovStoreIndexed {
                frm: lane,
                rn: R::R4,
            },
        ),
        (14, I::LdsLPr { rm: R::R15 }),
        (16, I::Rts),
        (18, I::Nop),
    ];
    let functions = [
        Function::new(0, &code, Contract::default()),
        Function::external(0x80, Contract::default()),
    ];
    let mode = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);
    let setup = Sh4CallSetup {
        first: 2,
        call: 10,
        arguments: &[],
        float_fields: &[],
    };
    let check = |bits| {
        let fields = [((R::R4, 0), 7), ((R::R4, 4), bits)];
        let claim = Sh4InitializedCall {
            setup,
            constant_fields: &fields,
        };
        verify_sh4_initialized_calls(&functions, mode, 4, &[], &[claim], |s| {
            matches!(s.pc, 4 | 12)
        })
    };
    let one = 1.0_f32.to_bits();
    check(one)?;
    let error = check(1).unwrap_err();
    assert!(matches!(
        error,
        Error::Setup(SetupError::Constant(12, writes::Error::Value((R::R4, 4), 1, actual))) if actual == one
    ));
    println!("{error}");
    Ok(())
}
