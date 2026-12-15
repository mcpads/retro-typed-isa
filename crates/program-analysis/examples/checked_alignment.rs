//! An aligned literal can hold a misaligned pointer. Resolve the load from
//! the final image, then check the next instruction's effective address.

use program_analysis::{
    RegisterAnalysis,
    alignment::{Access, Error, verify_sh4},
};
use sh4::{
    AnalysisPoint, FloatBank, GeneralRegisterBank, Instruction as I, Location, Register,
    Sh4Pr0Sz0 as Cpu,
};
use typed_isa_core::AccessKind;

fn point(pc: u32) -> AnalysisPoint {
    AnalysisPoint::for_profile::<Cpu>(pc, GeneralRegisterBank::Primary, FloatBank::Primary)
}

fn read_field(base: u32) -> Result<Vec<Access>, Error> {
    let code = [
        (
            0x1000,
            I::MovLPcRel {
                disp: 3,
                rn: Register::R1,
            },
        ),
        (
            0x1002,
            I::MovLDispLoad {
                disp: 1,
                rm: Register::R1,
                rn: Register::R2,
            },
        ),
    ];
    let input = Location::General(point(0x1000).general_register(Register::R1));
    let facts = RegisterAnalysis::<Cpu>::analyze_with_literals(
        &code,
        point(0x1000),
        &[input],
        &[(0x1010, base.to_le_bytes())],
    )
    .expect("valid code and literal");
    verify_sh4::<Cpu>(&code[1].1, point(code[1].0), |loc| {
        facts.before(1, &loc)?.constant
    })
}

fn main() {
    let accesses = read_field(0x6000).unwrap();
    assert_eq!(accesses.len(), 1);
    assert_eq!(accesses[0].kind, AccessKind::Read);
    assert_eq!(accesses[0].bytes.first(), 0x6004);
    assert_eq!(accesses[0].bytes.last(), 0x6007);
    let error = read_field(0x6002).unwrap_err();
    assert_eq!(
        error,
        Error::Misaligned {
            address: 0x6006,
            alignment: 4
        }
    );
    println!("Checked the aligned field and rejected the moved field ({error}).");
}
