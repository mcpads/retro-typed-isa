// Clear a four-byte record, then put the low nibbles of C and E in
// its second byte. The caller owns a disjoint page of RAM at 0xC000.
use program_analysis::{
    ByteSpan,
    calls::sm83::{Contract, GuardError, Origin, PackedWord, PackingError, verify},
};
use sm83::{
    AluOperation::{And, Or, Xor},
    Assembler,
    ByteOperand::{A, B, IndirectHl},
    ByteRegister, Condition, IndirectAddress, Instruction as I, MemoryAddress,
    Register16::{De, Hl},
    RotateShiftOperation::Swap,
    StackRegister,
};
use std::error::Error;

fn check(count: u8, mask: u8) -> Result<(), Box<dyn Error>> {
    let mut asm = Assembler::new();
    asm.emit(I::Load16Immediate(Hl, 0xC000))
        .emit(I::Alu8(Xor, A))
        .emit(I::Load8Immediate(B, count))
        .label("clear")
        .emit(I::LoadIndirectFromA(IndirectAddress::HlIncrement))
        .emit(I::Decrement8(B))
        .jump_relative_if(Condition::Nz, "clear")
        .label("save_bc")
        .emit(I::Push(StackRegister::Bc))
        .label("save_de")
        .emit(I::Push(StackRegister::De))
        .emit(I::Load16Immediate(De, 0xC001))
        .label("pack")
        .emit(I::LoadHlFromSpPlus(2)) // saved C
        .emit(I::Load8(A, IndirectHl))
        .emit(I::AluImmediate(And, mask))
        .emit(I::Load8(B, A))
        .emit(I::LoadHlFromSpPlus(0)) // saved E
        .emit(I::Load8(A, IndirectHl))
        .emit(I::AluImmediate(And, 0x0F))
        .emit(I::RotateShift(Swap, A))
        .emit(I::Alu8(Or, B))
        .label("write")
        .emit(I::LoadIndirectFromA(IndirectAddress::De))
        .emit(I::Increment16(De))
        .label("restore")
        .emit(I::Pop(StackRegister::De))
        .emit(I::Pop(StackRegister::Bc))
        .emit(I::Return);

    let program = asm.assemble(0x200)?;
    let pc = |name| program.instruction_label(name).expect("known instruction");
    let code: Vec<_> = program
        .instruction_spans()
        .iter()
        .map(|s| (s.location, s.instruction))
        .collect();
    let contract = Contract {
        stack_bytes: 2, // return word at entry SP
        return_offset: Some(0),
        ..Contract::default()
    };
    // Grant only the two stores known to be separate from the stack.
    let proof = verify(&code, program.origin(), &contract, |site, addr| {
        (site == pc("clear") && addr == MemoryAddress::RegisterIndirect(Hl))
            || (site == pc("write") && addr == MemoryAddress::RegisterIndirect(De))
    })?;

    // Take the extent from the record format, independently of LD B.
    let record = ByteSpan::new(0xC000, 4).unwrap();
    proof.verify_byte_fill(program.origin()..pc("save_bc"), pc("clear"), record, 0)?;

    // Packing checks stores relative to DE. Check the initial cursor too.
    let entry = proof.before(pc("pack")).unwrap();
    if entry.register(ByteRegister::D) != Some(Origin::Constant(0xC0))
        || entry.register(ByteRegister::E) != Some(Origin::Constant(1))
    {
        return Err("expected DE to point at the second record byte".into());
    }
    let words = [
        PackedWord {
            push: pc("save_bc"),
            register: StackRegister::Bc,
            bits: 4,
        },
        PackedWord {
            push: pc("save_de"),
            register: StackRegister::De,
            bits: 4,
        },
    ];
    proof.verify_word_packing(pc("pack")..pc("restore"), &words)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    check(4, 0x0F)?;
    let length = check(5, 0x0F).unwrap_err();
    assert!(matches!(
        length.downcast_ref(),
        Some(GuardError::Invalid(..))
    ));
    println!("{length}");

    // C bit 4 would leak into the bit reserved for E bit 0.
    let mask = check(4, 0x1F).unwrap_err();
    assert!(matches!(
        mask.downcast_ref(),
        Some(PackingError::Bit(_, 0, 4, 0, 0))
    ));
    println!("{mask}");
    Ok(())
}
