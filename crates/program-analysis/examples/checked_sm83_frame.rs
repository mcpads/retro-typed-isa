//! A synthetic inline hook calls a restart vector. The next instruction
//! reads C, and the enclosing routine later pops the original BC.

use program_analysis::calls::sm83::{Call, Contract, Origin, verify};
use sm83::{Assembler, ByteRegister as R, Instruction as I, RestartVector, StackRegister as S};

fn restores_c(restore: bool) -> bool {
    let mut asm = Assembler::new();
    asm.emit(I::Push(S::Bc))
        .label("dispatch")
        .emit(I::Restart(RestartVector::H08));
    if restore {
        asm.emit(I::Pop(S::Bc)).emit(I::Push(S::Bc));
    } else {
        asm.emit(I::Nop).emit(I::Nop);
    }
    let program = asm.assemble(0x300).unwrap();
    let code: Vec<_> = program
        .instruction_spans()
        .iter()
        .map(|s| (s.location, s.instruction))
        .collect();
    let call = Call {
        site: program.instruction_label("dispatch").unwrap(),
        target: 8,
        stack_results: 0,
    };
    let contract = Contract {
        calls: &[call],
        continuations: &[0x304],
        ..Contract::default()
    };
    let proof = verify(&code, program.origin(), &contract, |_, _| false).unwrap();
    assert_eq!(proof.peak_bytes(), 4);
    // The caller requires C at the top of the stack on arrival at RST.
    let dispatch = proof
        .instructions(program.origin()..0x304)
        .unwrap()
        .find(|step| step.pc == call.site)
        .unwrap();
    assert_eq!(dispatch.instruction, I::Restart(RestartVector::H08));
    assert_eq!(dispatch.frame.stack(0), Some(Origin::Input(R::C)));
    let exit = proof.before(0x304).unwrap();
    assert_eq!(exit.depth(), 2);
    assert_eq!(exit.stack(0), Some(Origin::Input(R::C)));
    assert_eq!(exit.stack(1), Some(Origin::Input(R::B)));
    exit.register(R::C) == Some(Origin::Input(R::C))
}

fn main() {
    assert!(restores_c(true));
    assert!(!restores_c(false));
    println!("Both hooks save BC. Only the first restores C before the continuation.");
}
