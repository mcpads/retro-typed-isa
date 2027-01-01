// Validate a three-byte tag sequence, then map unrecognized bytes to zero.
// Both loops read the same stable RAM. The stack and destination are disjoint.
use program_analysis::{
    ByteSpan,
    calls::sm83::{Contract, CopyLoop, GuardError, verify},
    routines::sm83::Scan,
};
use sm83::{
    AluOperation::{Add, Cp, Or, Xor},
    Assembler,
    ByteOperand::{A, B, D, E, IndirectHl},
    ByteRegister,
    Condition::{self, Nz, Z},
    IndirectAddress, Instruction as I, MemoryAddress,
    Register16::{De, Hl},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut a = Assembler::new();
    let read = I::LoadAFromIndirect(IndirectAddress::HlIncrement);
    a.emit(I::Load8Immediate(E, 0))
        .emit(I::Load16Immediate(Hl, 0xc100))
        .emit(I::Load8Immediate(D, 3))
        .label("tag")
        .emit(I::Load8(A, E))
        .emit(I::AluImmediate(Add, 0x30))
        .emit(I::Alu8(Cp, IndirectHl))
        .jump_relative_if(Nz, "pad")
        .emit(I::Increment8(E))
        .emit(I::Decrement8(D))
        .emit(I::Increment16(Hl)) // preserves Z from DEC D
        .jump_relative_if(Nz, "tag")
        .jump_relative("length")
        .label("pad") // include the first mismatch
        .emit(read)
        .emit(I::AluImmediate(Cp, 0xff))
        .jump_relative_if(Nz, "reject")
        .emit(I::Decrement8(D))
        .jump_relative_if(Nz, "pad")
        .label("length")
        .emit(I::Load8(A, E))
        .emit(I::Alu8(Or, A))
        .jump_relative_if(Z, "reject")
        .label("copy")
        .emit(I::Load16Immediate(Hl, 0xc100))
        .emit(I::Load16Immediate(De, 0xc200))
        .emit(I::Load8Immediate(B, 3))
        .label("byte")
        .emit(read)
        .emit(I::AluImmediate(Cp, 0x30))
        .jump_relative_if(Condition::C, "clear")
        .emit(I::AluImmediate(Cp, 0x33))
        .jump_relative_if(Condition::C, "write")
        .label("clear")
        .emit(I::Alu8(Xor, A))
        .label("write")
        .emit(I::LoadIndirectFromA(IndirectAddress::De))
        .emit(I::Increment16(De))
        .emit(I::Decrement8(B))
        .jump_relative_if(Nz, "byte")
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
    let proof = verify(&code, program.origin(), &contract, |site, addr| {
        site == pc("write") && addr == MemoryAddress::RegisterIndirect(De)
    })?;

    // The format accepts 30, 30 31, or 30 31 32 followed by FF padding.
    let source = ByteSpan::new(0xc100, 3).unwrap();
    Scan {
        source,
        remaining: ByteRegister::D,
        length: ByteRegister::E,
        reject: pc("reject"),
    }
    .verify_prefix(&proof, program.origin()..pc("copy"), 0x30, 0xff)?;
    let copy = CopyLoop {
        head: pc("byte"),
        destination: ByteSpan::new(0xc200, 3).unwrap(),
    };
    let range = pc("copy")..pc("done");
    let format = |x| if (0x30..=0x32).contains(&x) { x } else { 0 };
    proof.verify_mapped_copy(range.clone(), source, copy, format)?;

    // A narrower format disagrees precisely on the third tag.
    let err = proof
        .verify_mapped_copy(
            range,
            source,
            copy,
            |x| {
                if x == 0x32 { 0 } else { format(x) }
            },
        )
        .unwrap_err();
    assert_eq!(err, GuardError::MappedByte(pc("write"), 0x32, 0, 0x32));
    println!("{err}");
    Ok(())
}
