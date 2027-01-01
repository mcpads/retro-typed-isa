//! Operand and placement changes must preserve the condition inputs.
//! The required masks are checked against the Lean predicates.
use super::branch;
use crate::inputs::{MOS, TLCS, ZILOG, reads};
use typed_isa_core::{AccessKind, AccessOccurrence, StaticSemantics};

#[kani::proof]
#[kani::unwind(6)]
fn jp() {
    use z80::{Condition::*, Flag, Instruction, Z80};
    let cc = kani::any::<usize>() & 7;
    let addr: u16 = kani::any();
    let pc: u16 = kani::any();
    let cond = [Nz, Z, Nc, C, Po, Pe, P, M][cc];
    let op = Instruction::JpCond(cond, addr);
    let facts = Z80::semantics(&op, &pc).unwrap();
    let bit = |flag| match flag {
        Flag::Carry => 2,
        Flag::Zero => 4,
        Flag::Sign => 8,
        Flag::ParityOverflow => 16,
        _ => panic!("unexpected JP flag"),
    };
    let flags = bit(crate::inputs::jp_flag(&facts.location_accesses));
    assert_eq!(flags, ZILOG[cc >> 1]);
    let (flag, set) = cond.flag_test();
    assert_eq!(bit(flag), flags);
    assert_eq!(set, cc & 1 != 0);
    branch(
        facts.control_flow,
        addr,
        Some((u32::from(pc) + 3) as u16),
        None,
    );
}

#[kani::proof]
#[kani::unwind(4)] // JR reads at most S, V and Z.
fn jr() {
    use tlcs900h::{
        AnalysisPoint as At, Condition::*, Instruction, Location, MainInstruction, Tlcs900H,
    };
    let pc = kani::any::<u32>() & 0xff_ffff;
    let bank = kani::any::<u8>() & 3;
    let d: i8 = kani::any();
    let cc = kani::any::<usize>() & 15;
    let condition = [
        False,
        LessThan,
        LessOrEqual,
        UnsignedLessOrEqual,
        ParityEvenOrOverflow,
        Minus,
        Zero,
        Carry,
        True,
        GreaterOrEqual,
        GreaterThan,
        UnsignedGreaterThan,
        ParityOddOrNoOverflow,
        Plus,
        NotZero,
        NotCarry,
    ][cc];
    let point = |n: i32| At::with_current_bank(n.rem_euclid(1 << 24) as u32, bank);
    let base = pc as i32 + 2;
    let op = Instruction::Main(MainInstruction::JumpRelative {
        condition,
        displacement: d,
    });
    let facts = Tlcs900H::semantics(&op, &point(pc as i32)).unwrap();
    let flags = reads(&facts.location_accesses, |loc| match loc {
        Location::ParityOverflowFlag => 1,
        Location::CarryFlag => 2,
        Location::ZeroFlag => 4,
        Location::SignFlag => 8,
        _ => panic!("unexpected JR input"),
    });
    assert_eq!(flags, TLCS[cc & 7]);
    let flow = facts.control_flow;
    if cc == 0 {
        assert!(matches!(
            flow.action,
            typed_isa_core::ControlAction::Continue
        ));
        assert_eq!(flow.fallthrough, Some(point(base)));
        assert!(flow.delay_slot.is_none());
    } else {
        branch(
            flow,
            point(base + i32::from(d)),
            (cc != 8).then_some(point(base)),
            None,
        );
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn huc() {
    let pc = kani::any();
    let d = kani::any();
    huc_flag(0x10, pc, d);
    huc_flag(0x30, pc, d);
    huc_flag(0x50, pc, d);
    huc_flag(0x70, pc, d);
    huc_flag(0x90, pc, d);
    huc_flag(0xb0, pc, d);
    huc_flag(0xd0, pc, d);
    huc_flag(0xf0, pc, d);
}

fn huc_flag(opcode: u8, pc: u16, d: i8) {
    use huc6280::{
        AnalysisPoint as At, HuC6280, Instruction, Location::Status, Operand, StatusLocation::*,
        TState,
    };
    let op = Instruction::from_opcode(opcode, Operand::Relative(d)).unwrap();
    let facts = HuC6280::semantics(&op, &At::new(pc, TState::Set)).unwrap();
    let mut flags = 0;
    let mut clear = false;
    for access in &facts.location_accesses {
        assert_eq!(access.occurrence, AccessOccurrence::Always);
        match (access.location, access.kind) {
            (Status(MemoryOperation), AccessKind::Write) => clear = true,
            (Status(Overflow), AccessKind::Read) => flags |= 1,
            (Status(Carry), AccessKind::Read) => flags |= 2,
            (Status(Zero), AccessKind::Read) => flags |= 4,
            (Status(Negative), AccessKind::Read) => flags |= 8,
            _ => panic!("unexpected HuC6280 access"),
        }
    }
    assert!(clear);
    assert_eq!(flags, MOS[usize::from(opcode >> 6)]);
    let base = i32::from(pc) + 2;
    let point = |n: i32| At::new(n as u16, TState::Clear);
    branch(
        facts.control_flow,
        point(base + i32::from(d)),
        Some(point(base)),
        None,
    );
}
