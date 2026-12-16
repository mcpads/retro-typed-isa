// R4 and R5 point to aligned, readable inputs disjoint from code and stack.
// Return 1 only when the signed word exceeds the signed halfword.
use program_analysis::calls::{
    ComparisonLoad, ComparisonRoutes, Contract, Error, Function, RouteError,
    verify_sh4_with_literals,
};
use sh4::{Assembler, FpscrState, FpuPrecision, FpuTransferSize, Instruction as I, Register as R};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mode = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);
    let mut asm = Assembler::new();
    asm.label("limit")
        .emit(I::MovWLoad {
            rm: R::R5,
            rn: R::R2,
        })
        .label("value")
        .emit(I::MovLLoad {
            rm: R::R4,
            rn: R::R3,
        })
        .emit(I::CmpGt {
            rn: R::R3,
            rm: R::R2,
        })
        .bf("wait")
        .label("ready")
        .emit(I::Rts)
        .emit(I::MovImm { rn: R::R0, imm: 1 })
        .label("wait")
        .emit(I::Rts)
        .emit(I::MovImm { rn: R::R0, imm: 0 });

    let program = asm.assemble(0x100, mode)?;
    let pc = |name| program.label_location(name).unwrap();
    let code: Vec<_> = program
        .instruction_spans()
        .iter()
        .map(|s| (s.location, s.instruction))
        .collect();
    let check = |equal| {
        let routes = [ComparisonRoutes {
            left: ComparisonLoad::Word32(pc("value")),
            right: ComparisonLoad::Signed16(pc("limit")),
            signed: true,
            less: pc("wait"),
            equal,
            greater: pc("ready"),
        }];
        let body = Function::new(program.origin(), &code, Contract::default())
            .with_comparison_routes(&routes);
        verify_sh4_with_literals(&[body], mode, 4, &[], |_| false)
    };
    check(pc("wait"))?;

    // Claiming that equality reaches "ready" contradicts the strict test.
    let error = check(pc("ready")).unwrap_err();
    assert!(matches!(error, Error::Route(RouteError::PairMismatch {
        left, right, expected, actual, ..
    }) if left == right && expected == pc("ready") && actual == pc("wait")));
    println!("{error}");
    Ok(())
}
