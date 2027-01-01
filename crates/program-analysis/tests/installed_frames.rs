//! The untrusted stack certificate has no instruction bytes. A successfully
//! reconstructed bound must retain the exact locally certified routines.
#![cfg(any(
    feature = "z80-core",
    feature = "w65c816",
    feature = "m68000-core",
    feature = "arm7tdmi"
))]
use program_analysis::{
    frames::{Contract, verify_calls},
    memory::OutputError,
};

#[cfg(feature = "z80-core")]
#[test]
fn a_proposal_can_justify_equal_costs_but_cannot_choose_the_code() {
    use program_analysis::frames::{Call, CallCertificate, StackClaim, z80::certify};
    use z80::{
        Instruction as I,
        StackRegister::{Bc, De},
    };
    let graph = |pair| {
        let leaf = Contract {
            alignment: 1,
            returns: (),
            preserves: &[],
            calls: &[],
        };
        let root = certify(
            &[(0x1000, I::Call(0x2000)), (0x1003, I::Ret)],
            0x1000,
            &Contract {
                calls: &[Call {
                    input: 0,
                    target: 0x2000,
                    preserves: &[],
                    returns: (),
                }],
                ..leaf
            },
        )
        .unwrap();
        let child = certify(
            &[
                (0x2000, I::Push(pair)),
                (0x2001, I::Pop(pair)),
                (0x2002, I::Ret),
            ],
            0x2000,
            &leaf,
        )
        .unwrap();
        [root, child]
    };
    let proposal = CallCertificate {
        claims: vec![
            StackClaim { rank: 1, peak: 4 },
            StackClaim { rank: 0, peak: 2 },
        ],
    };
    let first = graph(Bc);
    let other = graph(De);
    let image = [0xcd, 0, 0x20, 0xc9, 0xc5, 0xc1, 0xc9];
    let map = |a: u32| match a {
        0x1000..=0x1003 => Some((a - 0x1000) as usize),
        0x2000..=0x2002 => Some((a - 0x2000 + 4) as usize),
        _ => None,
    };
    for bounds in [
        verify_calls(&first).unwrap(),
        proposal.check(&first).unwrap(),
    ] {
        bounds.check_output(&image, map).unwrap();
        assert_eq!(
            bounds.check_output(&image, |a| if a == 0x2002 { Some(3) } else { map(a) }),
            Err(OutputError::Collision {
                first: 0x1003,
                second: 0x2002,
                offset: 3
            })
        );
    }
    assert!(matches!(
        proposal.check(&other).unwrap().check_output(&image, map),
        Err(OutputError::Mismatch {
            address: 0x2000,
            expected: 0xd5,
            actual: 0xc5,
            ..
        })
    ));
}

#[cfg(feature = "m68000-core")]
#[test]
fn original_pc_for_decoding_and_bus_coordinates_for_mapping() {
    use m68000::{
        AnalysisPoint, CodeLocation, Instruction::ReturnFromSubroutine, PrivilegeMode::Supervisor,
    };
    use program_analysis::frames::m68000::certify;
    let pc = CodeLocation::new(0x0100_2000);
    let body = certify(
        &[(pc, ReturnFromSubroutine)],
        AnalysisPoint::new(pc, Supervisor),
        &Contract {
            alignment: 2,
            preserves: &[],
            returns: (),
            calls: &[],
        },
    )
    .unwrap();
    body.check_output(&[0x4e, 0x75], |a| Some((a - 0x2000) as usize))
        .unwrap();
    assert!(matches!(
        verify_calls(&[body])
            .unwrap()
            .check_output(&[0x75, 0x4e], |a| Some((a - 0x2000) as usize)),
        Err(OutputError::Mismatch {
            address: 0x2000,
            ..
        })
    ));
}

#[cfg(feature = "w65c816")]
#[test]
fn rep_changes_the_selected_profile_for_the_next_immediate() {
    use program_analysis::frames::w65c816::certify;
    use w65c816::{
        AddressingMode::{Immediate, ImmediateByte, Implied},
        AnalysisPoint, CodeLocation, CpuMode, Instruction,
        Mnemonic::{Lda, Rep, Rts, Sep},
        Operand,
        ReturnAddressRule::Subroutine,
    };
    let pc = |o| CodeLocation::new(0x81, o);
    let code = [
        (
            pc(0x1000),
            Instruction::new(Rep, ImmediateByte, Operand::Byte(0x20)),
        ),
        (
            pc(0x1002),
            Instruction::new(Lda, Immediate, Operand::Word(0x1234)),
        ),
        (
            pc(0x1005),
            Instruction::new(Sep, ImmediateByte, Operand::Byte(0x20)),
        ),
        (pc(0x1007), Instruction::new(Rts, Implied, Operand::None)),
    ];
    let body = certify(
        &code,
        AnalysisPoint::new(pc(0x1000), CpuMode::NATIVE_M8_X8),
        &Contract {
            alignment: 1,
            preserves: &[],
            returns: Subroutine,
            calls: &[],
        },
    )
    .unwrap();
    let image = [0xc2, 0x20, 0xa9, 0x34, 0x12, 0xe2, 0x20, 0x60];
    let map = |pc: u32| Some((pc - 0x81_1000) as usize);
    body.check_output(&image, map).unwrap();
    let complete = verify_calls(&[body]).unwrap();
    complete.check_output(&image, map).unwrap();
    let mut short = image;
    short[4] = 0xe2;
    assert!(matches!(
        complete.check_output(&short, map),
        Err(OutputError::Mismatch {
            address: 0x81_1004,
            ..
        })
    ));
}

#[cfg(feature = "arm7tdmi")]
#[test]
fn shared_arm_family_keeps_each_instruction_set() {
    use arm7tdmi::{
        AnalysisPoint as P, ArmInstruction as A, Condition::Always, ExecutionState::Arm,
        ProcessorMode::Irq, Register, ThumbInstruction as T,
    };
    use program_analysis::frames::arm::{certify_arm7, certify_thumb7};
    let c = Contract {
        alignment: 8,
        returns: Arm,
        calls: &[],
        preserves: &[],
    };
    let a = certify_arm7(
        &[(
            0,
            A::BranchExchange {
                target: Register::LINK,
                condition: Always,
            },
        )],
        P::arm(0, Irq),
        &c,
    )
    .unwrap();
    let t = certify_thumb7(
        &[(
            4,
            T::BranchExchange {
                source: Register::LINK,
            },
        )],
        P::thumb(4, Irq),
        &c,
    )
    .unwrap();
    let bounds = verify_calls(&[a, t]).unwrap();
    let map = |a| Some(a as usize);
    bounds
        .check_output(&[0x1e, 0xff, 0x2f, 0xe1, 0x70, 0x47], map)
        .unwrap();
    assert!(matches!(
        bounds.check_output(&[0x1e, 0xff, 0x2f, 0xe1, 0x70], map),
        Err(OutputError::Outside {
            address: 5,
            offset: 5,
            ..
        })
    ));
}
