// Two used words followed by one padding word. The buffer is stable and
// disjoint from the stack. Both the word count and the length are in slots.
use program_analysis::{
    ByteSpan,
    calls::sm83::{Contract, GuardError, Origin, PaddedWords, verify},
};
use sm83::{
    AluOperation::Cp,
    Assembler,
    ByteOperand::{A, B, C, D, E, IndirectHl},
    ByteRegister,
    Condition::{self, Nc, Nz},
    IndirectAddress, Instruction as I,
    Register16::Hl,
    StackRegister::Af,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut a = Assembler::new();
    a.emit(I::Load8Immediate(C, 2))
        .label("scan")
        .emit(I::Load16Immediate(Hl, 0xc100))
        .emit(I::Load8Immediate(B, 3))
        .emit(I::Load8Immediate(D, 0))
        .label("head")
        .emit(I::LoadAFromIndirect(IndirectAddress::HlIncrement))
        .emit(I::Load8(E, A))
        .emit(I::Load8(A, IndirectHl))
        .emit(I::Push(Af))
        .emit(I::Load8(A, D))
        .emit(I::Alu8(Cp, C))
        .jump_relative_if(Condition::C, "used")
        .emit(I::Pop(Af))
        .emit(I::AluImmediate(Cp, 0xfe))
        .jump_relative_if(Nz, "reject")
        .emit(I::Load8(A, E))
        .emit(I::AluImmediate(Cp, 0xed))
        .jump_relative_if(Nz, "reject")
        .jump_relative("advance")
        .label("used")
        .emit(I::Pop(Af))
        .label("check")
        .emit(I::AluImmediate(Cp, 0x12))
        .jump_relative_if(Nz, "reject")
        .emit(I::Load8(A, E))
        .emit(I::AluImmediate(Cp, 0x35))
        .jump_relative_if(Nc, "reject")
        .label("advance")
        .emit(I::Increment16(Hl))
        .emit(I::Increment8(D))
        .emit(I::Decrement8(B))
        .jump_relative_if(Nz, "head")
        .label("done")
        .emit(I::Return)
        .label("reject")
        .emit(I::Return);
    let program = a.assemble(0x200)?;
    let pc = |name| program.instruction_label(name).unwrap();
    let code: Vec<_> = program
        .instruction_spans()
        .iter()
        .map(|s| (s.location, s.instruction))
        .collect();
    let contract = Contract {
        stack_bytes: 2,
        return_offset: Some(0),
        ..Default::default()
    };
    let proof = verify(&code, program.origin(), &contract, |_, _| false)?;
    assert_eq!(
        proof.before(pc("scan")).unwrap().register(ByteRegister::C),
        Some(Origin::Constant(2))
    );
    let scan = PaddedWords {
        source: ByteSpan::new(0xc100, 6).unwrap(),
        padding: 0xfeed,
        advance: pc("advance"),
        reject: pc("reject"),
    };
    proof.verify_padded_words(pc("scan")..pc("done"), scan, |w| {
        (0x1200..=0x1234).contains(&w)
    })?;

    // Check just the used arm against a narrower specification.
    let err = proof
        .verify_word_routes(pc("check")..scan.advance, ByteRegister::E, |w| {
            if (0x1200..0x1234).contains(&w) {
                scan.advance
            } else {
                scan.reject
            }
        })
        .unwrap_err();
    assert!(matches!(err, GuardError::WordRoute(_, 0x1234, _, _)));
    println!("{err}");
    Ok(())
}
