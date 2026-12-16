// Two tag bytes, one untouched byte, then two pairs of data bytes.
// The caller owns this RAM and establishes that the stack is disjoint.
use program_analysis::{
    ByteSpan,
    calls::sm83::{Contract, GuardError, StoreLoop, verify},
};
use sm83::{
    Assembler, ByteOperand::B, Condition::Nz, IndirectAddress, Instruction as I, MemoryAddress,
    Register16::De,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut asm = Assembler::new();
    let store = I::LoadIndirectFromA(IndirectAddress::De);
    asm.emit(I::Load16Immediate(De, 0xc000))
        .emit(I::Load8Immediate(B, 2))
        .label("tags")
        .emit(store)
        .emit(I::Increment16(De))
        .emit(I::Decrement8(B))
        .jump_relative_if(Nz, "tags")
        .emit(I::Increment16(De)) // leave 0xc002 alone
        .emit(I::Load8Immediate(B, 2))
        .label("pairs")
        .emit(store)
        .emit(I::Increment16(De))
        .label("second")
        .emit(store)
        .emit(I::Increment16(De))
        .emit(I::Decrement8(B))
        .jump_relative_if(Nz, "pairs")
        .label("done")
        .emit(I::Return);
    let program = asm.assemble(0x200)?;
    let pc = |name| program.instruction_label(name).unwrap();
    let code: Vec<_> = program
        .instruction_spans()
        .iter()
        .map(|s| (s.location, s.instruction))
        .collect();
    let frame = Contract {
        stack_bytes: 2,
        return_offset: Some(0),
        ..Default::default()
    };
    let proof = verify(&code, program.origin(), &frame, |_, addr| {
        addr == MemoryAddress::RegisterIndirect(De)
    })?;
    let mut loops = [
        StoreLoop {
            head: pc("tags"),
            stores: &[pc("tags")],
            destination: ByteSpan::new(0xc000, 2).unwrap(),
        },
        StoreLoop {
            head: pc("pairs"),
            stores: &[pc("pairs"), pc("second")],
            destination: ByteSpan::new(0xc003, 4).unwrap(),
        },
    ];
    let interval = program.origin()..pc("done");
    proof.verify_counted_stores(interval.clone(), &loops)?;

    // A smaller output buffer cannot accommodate both pairs.
    loops[1].destination = ByteSpan::new(0xc003, 3).unwrap();
    let error = proof.verify_counted_stores(interval, &loops).unwrap_err();
    assert!(matches!(error, GuardError::Invalid(..)));
    println!("{error}");
    Ok(())
}
