//! Check two ways to reach a call in a synthetic Game Boy routine.
//! The caller supplies a single CPU address map. Cartridge banking and
//! what the called routine does are outside this example.

use program_analysis::RegisterAnalysis;
use sm83::{
    AssembledProgram, Assembler, ByteOperand, ByteRegister, Condition, Instruction as I, Location,
    Register16, Sm83,
};
use typed_isa_core::{ControlAction, ControlTarget};

const STACK: u16 = 0xd700;
const BUFFER: u16 = 0xc280;

fn assemble(low: u8) -> AssembledProgram {
    let mut asm = Assembler::new();
    asm.emit(I::Load16Immediate(Register16::Hl, STACK))
        .emit(I::LoadSpFromHl)
        .emit(I::Load16Immediate(Register16::Hl, BUFFER))
        .jump_relative_if(Condition::Z, "send")
        .emit(I::Load8Immediate(ByteOperand::L, low))
        .label("send")
        .call("writer")
        .label("resume")
        .jump_relative("resume")
        .label("table")
        .data(vec![0xc9]) // A byte resembling RET is still data.
        .label("writer")
        .emit(I::Load8Immediate(ByteOperand::IndirectHl, 1))
        .emit(I::Return);
    asm.assemble(0x200).unwrap()
}

fn check(program: &AssembledProgram) -> Result<(), &'static str> {
    let code: Vec<_> = program
        .instruction_spans()
        .iter()
        .map(|s| (s.location, s.instruction))
        .collect();
    let registers = [
        Location::Register(ByteRegister::H),
        Location::Register(ByteRegister::L),
        Location::StackPointer,
    ];
    let facts = RegisterAnalysis::<Sm83>::analyze(&code, program.origin(), &registers)
        .map_err(|_| "invalid control flow")?;
    let label = |name| program.instruction_label(name).ok_or("missing code label");
    let send = label("send")?;
    let nodes = facts.graph().facts().instructions();
    // Graph indices describe reachable instructions, independent of byte offsets.
    let call = nodes
        .iter()
        .position(|n| n.point == send)
        .ok_or("unreachable call")?;
    if !matches!(facts.graph().predecessors(call), Some([_, _])) {
        return Err("both paths must reach the call");
    }
    let expected = ControlAction::LinkedTransfer {
        target: ControlTarget::Direct(label("writer")?),
        return_site: label("resume")?,
    };
    let flow = &nodes[call].semantics.control_flow;
    if flow.action != expected || flow.fallthrough.is_some() {
        return Err("wrong call or continuation");
    }
    if facts.pair_before(call, Register16::Hl) != Some(BUFFER) {
        return Err("HL must point at the same buffer on both paths");
    }
    if facts.pair_before(call, Register16::Sp) != Some(STACK)
        || facts
            .after(call, &Location::StackPointer)
            .and_then(|v| v.constant)
            != Some(u32::from(STACK - 2))
    {
        return Err("wrong stack position at the call");
    }
    Ok(())
}

fn main() {
    let [low, _] = BUFFER.to_le_bytes();
    let program = assemble(low);
    assert_eq!(program.instruction_label("table"), None);
    check(&program).unwrap();
    println!("Both paths agree on HL and SP at the call.");
    let error = check(&assemble(low ^ 1)).expect_err("a conflicting low byte was accepted");
    println!("Changing L on one path fails because {error}.");
}
