//! Reference arithmetic widens each sum before projecting the destination.
use super::branch;
use typed_isa_core::StaticSemantics;

// Zilog UM0080. DJNZ has both the decremented-B path and the exit path.
#[kani::proof]
#[kani::unwind(8)]
fn djnz() {
    use z80::{Instruction, Z80};
    let pc: u16 = kani::any();
    let d: i8 = kani::any();
    let base = i32::from(pc) + 2;
    let flow = Z80::semantics(&Instruction::Djnz(d), &pc)
        .unwrap()
        .control_flow;
    branch(flow, (base + i32::from(d)) as u16, Some(base as u16), None);
}

// Hudson BBS7 reads a zero-page operand before the displacement.
#[kani::proof]
#[kani::unwind(8)]
fn bbs() {
    use huc6280::{AnalysisPoint as At, HuC6280, Instruction, Operand, TState};
    let pc: u16 = kani::any();
    let d: i8 = kani::any();
    let address: u8 = kani::any();
    let base = i32::from(pc) + 3;
    let op = Instruction::from_opcode(
        0xff,
        Operand::ZeroPageRelative {
            address,
            displacement: d,
        },
    )
    .unwrap();
    let flow = HuC6280::semantics(&op, &At::new(pc, TState::Set))
        .unwrap()
        .control_flow;
    let clear = |n: i32| At::new(n as u16, TState::Clear);
    branch(flow, clear(base + i32::from(d)), Some(clear(base)), None);
}

// Toshiba CPU900H-58. CALR retains the current register bank even when
// the PC crosses a 24-bit address boundary.
#[kani::proof]
#[kani::unwind(8)]
fn calr() {
    use tlcs900h::{AnalysisPoint as At, Instruction, MainInstruction, Tlcs900H};
    let pc = kani::any::<u32>() & 0xff_ffff;
    let bank = kani::any::<u8>() & 3;
    let d: i16 = kani::any();
    let op = Instruction::Main(MainInstruction::CallRelative(d));
    let flow = Tlcs900H::semantics(&op, &At::with_current_bank(pc, bank))
        .unwrap()
        .control_flow;
    let base = i32::try_from(pc).unwrap() + 3;
    let point = |x: i32| At::with_current_bank(x.rem_euclid(1 << 24) as u32, bank);
    branch(flow, point(base + i32::from(d)), None, Some(point(base)));
}

// M68000PRM BSR.W. PC + 2 is the base and PC + 4 is the return site.
#[kani::proof]
#[kani::unwind(8)]
fn bsr() {
    use m68000::{
        AnalysisPoint as At, BranchDisplacement, BranchKind, CodeLocation, Instruction, Mc68000,
        PrivilegeMode, SemanticError,
    };
    let pc = kani::any::<u32>() & !1;
    let d: i16 = kani::any();
    let op = Instruction::Branch {
        kind: BranchKind::Subroutine,
        displacement: BranchDisplacement::Word(d),
    };
    let point = |x| At::new(CodeLocation::new(x), PrivilegeMode::User);
    let result = Mc68000::semantics(&op, &point(pc));
    let dest = (i64::from(pc) + 2 + i64::from(d)) as u32;
    if dest % 2 != 0 {
        assert!(matches!(result, Err(SemanticError::UnalignedTarget { target }) if target == dest));
    } else {
        let at = point(dest);
        assert_eq!(at.location.bus_address(), dest % (1 << 24));
        branch(
            result.unwrap().control_flow,
            at,
            None,
            Some(point((u64::from(pc) + 4) as u32)),
        );
    }
}

// Toshiba CPU900H-90. In LDAR the selector follows the displacement.
// The address is relative to its own end, one byte before the successor.
fn ldar(wide: bool) {
    use tlcs900h::{
        AnalysisPoint as At, CurrentRegister, DestinationMemoryInstruction as Load,
        DestinationMemoryOperation, Instruction, Location, MemoryAddress, OperandSize, Reference,
        RegisterLocation, Tlcs900H,
    };
    use typed_isa_core::{AccessKind, AccessOccurrence, ControlAction, ReferenceKind};

    let pc = kani::any::<u32>() & 0xff_ffff;
    let bank = kani::any::<u8>() & 3;
    let d: i16 = kani::any();
    let register = CurrentRegister::new(kani::any::<u8>() & 7).unwrap();
    let op = Instruction::DestinationMemory(DestinationMemoryOperation {
        destination: MemoryAddress::PcRelative(d),
        instruction: if wide {
            Load::LoadAddressLong(register)
        } else {
            Load::LoadAddressWord(register)
        },
    });
    let at = At::with_current_bank(pc, bank);
    let facts = Tlcs900H::semantics(&op, &at).unwrap();
    let flow = facts.control_flow;
    assert!(matches!(flow.action, ControlAction::Continue));
    assert!(flow.delay_slot.is_none());
    assert_eq!(
        flow.fallthrough,
        Some(At::with_current_bank((pc + 5) % (1 << 24), bank))
    );

    let expected = (i64::from(pc) + 4 + i64::from(d)).rem_euclid(1 << 24);
    let [reference] = facts.static_references.as_slice() else {
        panic!("expected one address")
    };
    assert_eq!(reference.target, Reference::Address(expected as u32));
    assert_eq!(reference.kind, ReferenceKind::Address);
    assert_eq!(reference.occurrence, AccessOccurrence::Always);

    let [write] = facts.location_accesses.as_slice() else {
        panic!("expected one destination")
    };
    assert_eq!(
        write.location,
        Location::Register(RegisterLocation::Current {
            bank: at.current_bank,
            register,
            size: if wide {
                OperandSize::Long
            } else {
                OperandSize::Word
            }
        })
    );
    assert_eq!(write.kind, AccessKind::Write);
    assert_eq!(write.occurrence, AccessOccurrence::Always);
}

// Splitting the two selector classes avoids a symbolic instruction
// variant when the semantic path collects memory and register facts.
#[kani::proof]
#[kani::unwind(6)]
fn ldar_word() {
    ldar(false);
}

#[kani::proof]
#[kani::unwind(6)]
fn ldar_long() {
    ldar(true);
}
