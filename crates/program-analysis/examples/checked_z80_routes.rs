//! An unsigned selector controls a byte written through the incoming HL.
use program_analysis::dispatch::{Z80ByteRoutes, Z80RouteError};
use z80::{
    AluOperation, Assembler,
    ByteOperand::{A, B, IndirectHl},
    ByteRegister, Condition, Instruction as I, Location, Register16,
};

fn main() {
    let mut asm = Assembler::new();
    asm.emit(I::LdRR(A, B))
        .emit(I::AluImm(AluOperation::Cp, 96))
        .jr_cond(Condition::C, "small")
        .emit(I::LdRImm(A, 5))
        .jr("commit")
        .label("small")
        .emit(I::LdRImm(A, 3))
        .label("commit")
        .emit(I::LdRR(IndirectHl, A))
        .emit(I::LdRRImm(Register16::Hl, 0x6000))
        .emit(I::Jp(0x1800));
    let program = asm.assemble(0x1200).unwrap();
    let routes = Z80ByteRoutes::from_bytes(program.origin(), program.bytes()).unwrap();
    assert!(matches!(
        routes.prove(&[]),
        Err(Z80RouteError::Condition(_))
    ));
    for selector in 0..=255 {
        let exit = routes
            .prove(&[(Location::ByteRegister(ByteRegister::B), selector)])
            .unwrap();
        assert_eq!(exit.stored, Some(if selector < 96 { 3 } else { 5 }));
        assert_eq!(exit.destination, 0x1800);
        assert_eq!(exit.pair(Register16::Hl), Some(0x6000));
        assert!(!exit.written(ByteRegister::B));
    }
}
