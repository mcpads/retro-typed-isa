//! Resolve a pointer from an aligned literal, check the load's effective
//! address, and require the result to belong to the intended record.

use program_analysis::{
    RegisterAnalysis,
    alignment::{Access, Error, verify_sh4},
    bounds::{Table, check_disjoint},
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
    // The linker reserved two adjacent arrays. Neither address comes
    // from the literal we are about to inspect.
    let records = Table::new(0x6000, 2, 8).unwrap();
    let other = Table::new(0x6010, 2, 8).unwrap();
    check_disjoint(&[records.bytes(), other.bytes()]).unwrap();
    records.check_target(0x6000, 2).unwrap();
    let accesses = read_field(0x6000).unwrap();
    assert_eq!(accesses.len(), 1);
    assert_eq!(accesses[0].kind, AccessKind::Read);
    assert_eq!(accesses[0].bytes, records.field(0..=0, 4, 4, 4).unwrap());

    // Both moved loads meet the CPU's alignment requirement. The first
    // reads record 1, and the second reads a different object altogether.
    for moved in [0x6004, 0x6010] {
        let load = read_field(moved).unwrap()[0];
        assert!(records.check_access(0, load.bytes).is_err());
        assert!(records.check_target(moved, 2).is_err());
    }
    let error = read_field(0x6002).unwrap_err();
    assert_eq!(
        error,
        Error::Misaligned {
            address: 0x6006,
            alignment: 4
        }
    );
    println!("Rejected the wrong record, the wrong table and a misaligned load ({error}).");
}
