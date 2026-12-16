// A mapped byte window starts at CPU address 0x0200. The final byte is
// the next instruction, so only the decoded prefix should round-trip.
use sm83::{Condition, Instruction, Sm83};
use typed_isa_core::{ControlAction, ControlTarget, StaticSemantics, TypedIsa};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pc = 0x0200;
    let window = [0x20, 0x02, 0x00]; // JR NZ,+2 followed by NOP
    let decoded = Sm83::decode_one(&window, &pc)?;
    let op = decoded.instruction();
    assert_eq!(*op, Instruction::JumpRelativeIf(Condition::Nz, 2));
    assert_eq!(decoded.source().as_slice(), &window[..2]);
    assert_eq!(&Sm83::encode_one(op, &pc)?, decoded.source());

    let flow = Sm83::semantics(op, &pc)?.control_flow;
    let ControlAction::Transfer {
        target: ControlTarget::Direct(taken),
    } = flow.action
    else {
        return Err("expected a direct branch".into());
    };
    let next = flow.fallthrough.ok_or("expected a conditional branch")?;
    assert_eq!((taken, next), (0x0204, 0x0202));
    println!("Taken {taken:#06x}, fallthrough {next:#06x}");
    Ok(())
}
