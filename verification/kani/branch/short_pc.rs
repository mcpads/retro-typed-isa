//! Keep the 16-bit PC sum separate from the bank and from the public
//! W65C816 rule that the sequential PC must still fit in that bank.
use crate::inputs::{MOS, ZILOG, reads};
use typed_isa_core::{ControlAction, ControlFlow, ControlTarget, StaticSemantics};

fn branch<P: Eq, I, B>(flow: ControlFlow<P, I, B>, target: P, next: Option<P>) {
    let ControlAction::Transfer {
        target: ControlTarget::Direct(addr),
    } = flow.action
    else {
        panic!("expected a direct branch")
    };
    assert!(addr == target);
    assert!(flow.fallthrough == next);
    assert!(flow.delay_slot.is_none());
}

#[kani::proof]
#[kani::unwind(6)]
fn relative8() {
    use sm83::{Condition::*, Instruction as Gb, Location, Sm83, StatusLocation};

    let pc = kani::any::<u16>();
    let d = kani::any::<i8>();
    let base = i32::from(pc) + 2;
    let target = (base + i32::from(d)) as u16;
    let next = Some(base as u16);
    let cc = kani::any::<usize>() & 3;
    let op = Gb::JumpRelativeIf([Nz, Z, Nc, C][cc], d);
    let facts = Sm83::semantics(&op, &pc).unwrap();
    let flags = reads(&facts.location_accesses, |loc| match loc {
        Location::Status(StatusLocation::Zero) => 4,
        Location::Status(StatusLocation::Carry) => 2,
        _ => panic!("unexpected JR input"),
    });
    assert_eq!(flags, ZILOG[cc >> 1]);
    branch(facts.control_flow, target, next);
}

#[kani::proof]
#[kani::unwind(6)]
fn mos() {
    let pc = kani::any::<u16>();
    let d = kani::any::<i8>();
    // Keep the opcode table index concrete for each symbolic PC and displacement.
    mos_branch(0x10, pc, d);
    mos_branch(0x30, pc, d);
    mos_branch(0x50, pc, d);
    mos_branch(0x70, pc, d);
    mos_branch(0x90, pc, d);
    mos_branch(0xb0, pc, d);
    mos_branch(0xd0, pc, d);
    mos_branch(0xf0, pc, d);
}

fn mos_branch(opcode: u8, pc: u16, d: i8) {
    use rp2a03::{Instruction, Operand, Rp2A03};
    let base = i32::from(pc) + 2;
    let target = (base + i32::from(d)) as u16;
    let next = Some(base as u16);
    let op = Instruction::from_opcode(opcode, Operand::Relative(d)).unwrap();
    let facts = Rp2A03::semantics(&op, &pc).unwrap();
    let flags = reads(&facts.location_accesses, |loc| {
        use rp2a03::{Location::Status, StatusLocation::*};
        match loc {
            Status(Overflow) => 1,
            Status(Carry) => 2,
            Status(Zero) => 4,
            Status(Negative) => 8,
            _ => panic!("unexpected 6502 flag"),
        }
    });
    assert_eq!(flags, MOS[usize::from(opcode >> 6)]);
    branch(facts.control_flow, target, next);
}

// The opcode table lookup for BRL visits entries 0x00 through 0x82.
#[kani::proof]
#[kani::unwind(132)]
fn banked() {
    use w65c816::{
        AddressingMode, AnalysisPoint, CodeLocation, CpuMode, Instruction, Mnemonic, Operand,
        SemanticError, W65C816M8X8,
    };

    let bank = kani::any::<u8>();
    let pc = kani::any::<u16>();
    let d = kani::any::<i16>();
    let base = i32::from(pc) + 3;
    let target = (base + i32::from(d)) as u16;
    let point = |offset| AnalysisPoint::new(CodeLocation::new(bank, offset), CpuMode::NATIVE_M8_X8);
    let op = Instruction::new(
        Mnemonic::Brl,
        AddressingMode::Relative16,
        Operand::Relative16(d),
    );
    let result = W65C816M8X8::semantics(&op, &point(pc));
    if base <= i32::from(u16::MAX) {
        branch(result.unwrap().control_flow, point(target), None)
    } else {
        let Err(SemanticError::CrossesProgramBank { location, byte_len }) = result else {
            panic!("expected a bank boundary error")
        };
        assert_eq!(byte_len, 3);
        assert_eq!(location, point(pc).location());
    }
}
