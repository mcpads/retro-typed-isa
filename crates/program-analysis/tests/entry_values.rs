use program_analysis::{
    RegisterValue::{Constant, Unknown},
    ValuePathError, verify_value_paths, verify_value_paths_with_inputs,
};
use psx_r3000a::{
    Instruction as P,
    Location::{Gpr, Hi, Lo},
    PsxR3000A as Psx, Register as R,
};
use typed_isa_core::PathAction::{Continue, Exit, ResumeCall};

#[test]
fn caller_inputs_apply_only_to_tracked_words_at_entry() {
    let code = [
        (0, P::Jal { target: 512 }),
        (4, P::nop()),
        (8, P::Jr { rs: R::S0 }),
        (12, P::nop()),
    ];
    let (arg, zero) = (Gpr(R::A0), Gpr(R::ZERO));
    let check = |inputs: &[_]| {
        verify_value_paths_with_inputs::<Psx, _, _>(
            &code,
            0,
            &[arg, zero, Hi],
            inputs,
            (),
            |step, _, before, _| {
                assert_eq!(before.get(&zero), Constant(0));
                match step.index {
                    1 => {
                        assert_eq!(before.get(&arg), Constant(7));
                        Ok::<_, &str>(ResumeCall)
                    }
                    3 => {
                        assert_eq!(before.get(&arg), Unknown);
                        Ok(Exit)
                    }
                    _ => Ok(Continue),
                }
            },
        )
    };
    check(&[(arg, 7)]).unwrap();
    assert!(matches!(
        check(&[(arg, 7), (arg, 7)]),
        Err(ValuePathError::Input(1))
    ));
    for invalid in [zero, Gpr(R::A1), Hi] {
        assert!(matches!(
            check(&[(invalid, 0)]),
            Err(ValuePathError::Input(0))
        ));
    }
}

#[test]
fn exact_word_expressions_use_unsigned_comparison_and_both_product_words() {
    let a = R::A0;
    let b = R::A1;
    let code = [
        (
            0,
            P::Sltu {
                rd: R::T0,
                rs: a,
                rt: b,
            },
        ),
        (
            4,
            P::Subu {
                rd: R::T1,
                rs: b,
                rt: a,
            },
        ),
        (8, P::Mult { rs: a, rt: b }),
        (12, P::Mflo { rd: R::V0 }),
        (16, P::nop()),
        (20, P::nop()),
        (24, P::Multu { rs: a, rt: b }),
        (28, P::Jr { rs: R::RA }),
        (32, P::nop()),
    ];
    let tracked = [Gpr(a), Gpr(b), Gpr(R::T0), Gpr(R::T1), Gpr(R::V0), Lo, Hi];
    for (x, y, lt, diff, word, high) in [
        (0xffff_ffff, 2, 0, 3, 0xffff_fffe, 1),
        (0x8000_0000, 0x8000_0000, 0, 0, 0, 0x4000_0000),
        (5, 7, 1, 2, 35, 0),
    ] {
        verify_value_paths_with_inputs::<Psx, _, _>(
            &code,
            0,
            &tracked,
            &[(Gpr(a), x), (Gpr(b), y)],
            (),
            |step, _, _, after| {
                if step.index != 8 {
                    return Ok(Continue);
                }
                assert_eq!(after.get(&Gpr(R::T0)), Constant(lt));
                assert_eq!(after.get(&Gpr(R::T1)), Constant(diff));
                assert_eq!(after.get(&Gpr(R::V0)), Constant(word));
                assert_eq!(after.get(&Lo), Constant(word));
                assert_eq!(after.get(&Hi), Constant(high));
                Ok::<_, &str>(Exit)
            },
        )
        .unwrap();
    }
}

#[test]
fn partial_writes_retain_known_bits_and_reject_input_assumptions() {
    use v30::{
        AnalysisPoint, CodeLocation, Instruction::*, InterruptState, Location, Operand::*,
        Register8 as B, Register16 as W, V30,
    };
    let pc = |off| CodeLocation { seg: 2, off };
    let ax = Location::Register16(W::AX);
    let al = Location::Register8(B::AL);
    let code = [
        (
            pc(0),
            Mov {
                dest: Reg16(W::AX),
                src: Imm16(0x1234),
            },
        ),
        (
            pc(3),
            Mov {
                dest: Reg8(B::AL),
                src: Imm8(0x56),
            },
        ),
        (pc(5), Ret { pop: 0 }),
    ];
    let entry = AnalysisPoint::new(pc(0), InterruptState::Enabled);
    verify_value_paths::<V30, _, _>(
        &code,
        entry,
        &[ax.clone(), al.clone()],
        (),
        |step, _, before, after| {
            if step.index == 1 {
                assert_eq!(before.get(&ax), Constant(0x1234));
                assert_eq!(after.get(&ax), Constant(0x1256));
                assert_eq!(after.get(&al), Constant(0x56));
            }
            Ok::<_, &str>(if step.index == 2 { Exit } else { Continue })
        },
    )
    .unwrap();
    let error = verify_value_paths_with_inputs::<V30, _, _>(
        &code,
        entry,
        std::slice::from_ref(&al),
        &[(al.clone(), 0)],
        (),
        |_, _, _, _| Ok::<_, &str>(Continue),
    );
    assert!(matches!(error, Err(ValuePathError::Input(0))));
}

#[test]
fn fixed_width_indices_wrap_in_their_own_profile() {
    use w65c816::{
        AddressingMode as A, AnalysisPoint, CodeLocation, CpuMode, Instruction as I, Location,
        Mnemonic as M, Operand as O, RegisterLocation, W65C816M8X8 as W, Width,
    };
    let pc = |offset| CodeLocation::new(0x80, offset);
    let x = Location::Register(RegisterLocation::X(Width::Eight));
    let code = [
        (pc(0), I::new(M::Ldx, A::Immediate, O::Byte(255))),
        (pc(2), I::new(M::Inx, A::Implied, O::None)),
        (pc(3), I::new(M::Rts, A::Implied, O::None)),
    ];
    let entry = AnalysisPoint::new(pc(0), CpuMode::NATIVE_M8_X8);
    verify_value_paths::<W, _, _>(
        &code,
        entry,
        std::slice::from_ref(&x),
        (),
        |step, _, before, after| {
            if step.index == 1 {
                assert_eq!(before.get(&x), Constant(255));
                assert_eq!(after.get(&x), Constant(0));
            }
            Ok::<_, &str>(if step.index == 2 { Exit } else { Continue })
        },
    )
    .unwrap();
}

// Seed the fixed point once. An edge back to the entry must join with it.
#[test]
fn seeded_reaching_definitions_widen_at_entry_and_reject_invalid_seeds() {
    use program_analysis::{AnalysisError, Definition, RegisterAnalysis};
    let code = [
        (
            0,
            P::Addiu {
                rs: R::A0,
                rt: R::A0,
                immediate: 1,
            },
        ),
        (4, P::J { target: 0 }),
        (8, P::nop()),
    ];
    let arg = Gpr(R::A0);
    let zero = Gpr(R::ZERO);
    let regs = [arg, zero, Hi];
    let check = |args: &[_]| RegisterAnalysis::<Psx>::analyze_with_inputs(&code, 0, &regs, args);
    let facts = check(&[(arg, 5)]).unwrap();
    let head = facts.before(0, &arg).unwrap();
    assert_eq!(head.constant, None);
    assert_eq!(
        head.definitions,
        [Definition::Entry, Definition::Write(0)].into()
    );
    assert_eq!(facts.after(0, &arg).unwrap().constant, None);
    assert_eq!(facts.after(0, &zero).unwrap().constant, Some(0));
    assert!(matches!(
        check(&[(arg, 5), (arg, 5)]),
        Err(AnalysisError::Input(1))
    ));
    for bad in [zero, Gpr(R::A1), Hi] {
        assert!(matches!(check(&[(bad, 1)]), Err(AnalysisError::Input(0))));
    }
}

#[test]
fn a_seed_has_an_entry_origin_and_expires_after_a_delayed_write() {
    use program_analysis::{Definition, RegisterAnalysis};
    let reg = Gpr(R::T0);
    let code = [
        (
            0,
            P::Lw {
                rt: R::T0,
                base: R::SP,
                offset: 8,
            },
        ),
        (4, P::nop()),
        (8, P::nop()),
    ];
    let a = RegisterAnalysis::<Psx>::analyze_with_inputs(&code, 0, &[reg], &[(reg, 9)]).unwrap();
    let input = a.before(1, &reg).unwrap();
    assert_eq!(input.constant, Some(9));
    assert_eq!(input.definitions, [Definition::Entry].into());
    let loaded = a.before(2, &reg).unwrap();
    assert_eq!(loaded.constant, None);
    assert_eq!(loaded.definitions, [Definition::Write(0)].into());
}
