//! Profile-specific facts that a byte-only check would lose.

use checked_replacement::{CheckError, InlineReplacement, Inventory};
use typed_isa_core::{EdgeKind, StaticSemantics};

#[test]
fn w65c816_checks_the_full_entry_mode_partial_registers_and_the_resume_point() {
    use w65c816::{
        AddressingMode as A, AnalysisPoint, Assembler, CodeLocation, CpuMode, Instruction,
        Location, Mnemonic as M, Operand as O, RegisterLocation, W65C816M8X8, Width,
    };

    let origin = CodeLocation::new(0x81, 0x8000);
    let mode = CpuMode::NATIVE_M8_X8;
    let point = |i: usize| {
        Some(AnalysisPoint::new(
            CodeLocation::new(
                origin.bank(),
                origin.program_counter().checked_add(i.try_into().ok()?)?,
            ),
            mode,
        ))
    };
    let nop = Instruction::new(M::Nop, A::Implied, O::None);
    let original = Assembler::new()
        .emit(nop.clone())
        .emit(nop)
        .assemble(origin, mode)
        .unwrap();
    let change = |mnemonic, value| {
        Assembler::new()
            .emit(Instruction::new(mnemonic, A::ImmediateByte, O::Byte(value)))
            .assemble(origin, mode)
            .unwrap()
    };
    let sep = change(M::Sep, 0x10);
    let rep = change(M::Rep, 0x20);
    let protected = [Location::Register(RegisterLocation::X(Width::Sixteen))];
    let request = |candidate: &w65c816::AssembledProgram, entries: &[AnalysisPoint]| {
        InlineReplacement::<W65C816M8X8> {
            original: original.bytes(),
            replacement: candidate.bytes(),
            spans: candidate.instruction_spans(),
            protected: &protected,
            entries,
            retained: &[],
        }
        .check(point, |location| *location, |_| None)
        .map(|_| ())
    };
    assert!(matches!(
        request(&sep, &[]),
        Err(CheckError::Clobber { .. })
    ));
    assert!(matches!(
        request(&rep, &[]),
        Err(CheckError::Successor {
            inventory: Inventory::Replacement,
            offset: 0
        })
    ));
    let wrong_mode = AnalysisPoint::new(origin, CpuMode::Emulation);
    assert!(matches!(
        request(&original, &[wrong_mode]),
        Err(CheckError::Entry { offset: 0, .. })
    ));
    request(&original, &[point(0).unwrap()]).unwrap();
}

#[test]
fn delay_slots_and_loss_of_the_vr4300_fr_profile_block_replacement() {
    use vr4300::{
        AnalysisPoint, Assembler, Cp0Register, EqualityCondition, GeneralRegister as R,
        Instruction as I, StatusFr, Vr4300Fr1,
    };

    let start = 0x8000_0004;
    let point = |i| Some(AnalysisPoint::new(start + i as u64));
    let asm = |ins| {
        Assembler::new()
            .emit(ins)
            .assemble(start, StatusFr::One)
            .unwrap()
    };
    let ordinary = asm(I::LoadUpperImmediate {
        destination: R::AT,
        immediate: 3,
    });
    let status = I::MoveToCp0 {
        doubleword: false,
        source: R::T0,
        destination: Cp0Register::Status,
    };
    let branch = I::EqualityBranch {
        condition: EqualityCondition::Equal,
        likely: true,
        left: R::AT,
        right: R::ZERO,
        target: start + 0x20,
    };
    let caller =
        |ins: &I| Vr4300Fr1::analyze_sequence([(AnalysisPoint::new(start - 4), ins)]).unwrap();
    let check = |program: &vr4300::AssembledProgram,
                 retained: &[&typed_isa_core::ProfileSequence<Vr4300Fr1>]| {
        InlineReplacement::<Vr4300Fr1> {
            original: ordinary.bytes(),
            replacement: program.bytes(),
            spans: program.instruction_spans(),
            protected: &[],
            entries: &[],
            retained,
        }
        .check(point, |address| *address, |_| None)
        .map(|_| ())
    };
    check(&ordinary, &[]).unwrap();
    assert!(matches!(
        check(&ordinary, &[&caller(&branch)]),
        Err(CheckError::Incoming {
            kind: EdgeKind::DelaySlot(_),
            offset: 0,
            ..
        })
    ));
    // A profile-invalidating predecessor has an external fallthrough in
    // its own inventory, so target equality alone cannot authorize entry.
    assert!(matches!(
        check(&ordinary, &[&caller(&status)]),
        Err(CheckError::Incoming {
            kind: EdgeKind::Fallthrough,
            offset: 0,
            ..
        })
    ));
    assert!(matches!(
        check(&asm(status), &[]),
        Err(CheckError::Successor {
            inventory: Inventory::Replacement,
            ..
        })
    ));
}

#[test]
fn trap_handlers_and_declared_data_are_checked_even_when_the_bytes_decode() {
    use v810::{Assembler, Instruction, Register, RegisterOperation, V810};
    let start = 0xffff_ff9e;
    let mov = Instruction::Register {
        operation: RegisterOperation::Move,
        source: Register::ZERO,
        destination: Register::new(1).unwrap(),
    };
    let pair = Assembler::new()
        .emit(mov)
        .emit(mov)
        .assemble(start)
        .unwrap();
    let mixed = Assembler::new()
        .emit(mov)
        .data(&pair.bytes()[2..])
        .assemble(start)
        .unwrap();
    assert_eq!(mixed.bytes(), pair.bytes());
    let trap = V810::analyze_sequence([(0x1000, &Instruction::Trap(0))]).unwrap();
    let check = |candidate: &v810::AssembledProgram| {
        InlineReplacement::<V810> {
            original: pair.bytes(),
            replacement: candidate.bytes(),
            spans: candidate.instruction_spans(),
            protected: &[],
            entries: &[],
            retained: &[&trap],
        }
        .check(|i| start.checked_add(i as u32), |pc| *pc, |_| None)
        .map(|_| ())
    };
    assert!(matches!(
        check(&pair),
        Err(CheckError::Incoming {
            kind: EdgeKind::BoundaryTarget,
            offset: 2,
            ..
        })
    ));
    assert!(matches!(check(&mixed), Err(CheckError::Span { offset: 2 })));
}
