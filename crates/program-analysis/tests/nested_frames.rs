//! Stack observations from the listings and manual record widths in
//! verification/nested-frames.md. Inputs deliberately permute the calls.
#[cfg(any(feature = "arm7tdmi", feature = "m68000-core", feature = "w65c816"))]
use program_analysis::frames::Call;
#[cfg(any(
    feature = "arm7tdmi",
    feature = "m68000-core",
    feature = "w65c816",
    feature = "z80-core"
))]
use program_analysis::frames::{CallError, Contract, verify_calls};

#[cfg(any(feature = "arm7tdmi", feature = "m68000-core", feature = "w65c816"))]
fn claims(root: u32, child: u32) -> program_analysis::frames::CallCertificate {
    use program_analysis::frames::{CallCertificate, StackClaim};
    CallCertificate {
        claims: vec![
            StackClaim {
                peak: root,
                rank: 1,
            },
            StackClaim {
                peak: child,
                rank: 0,
            },
        ],
    }
}

#[cfg(feature = "z80-core")]
mod zilog {
    use super::*;
    use program_analysis::frames::z80::{Routine, certify};
    use z80::{ByteRegister, Instruction::*, StackRegister::Bc};

    fn body(at: u16, callee: Option<u16>, keep: bool, expect: bool, alignment: u32) -> Routine {
        let regs = &[ByteRegister::A];
        let mut code = Vec::new();
        let mut sites = Vec::new();
        if let Some(target) = callee {
            code.push((at, z80::Instruction::Call(target)));
            sites.push(program_analysis::frames::Call {
                input: 0,
                target,
                returns: (),
                preserves: if expect { regs } else { &[] },
            });
        }
        let p = at + if callee.is_some() { 3 } else { 0 };
        code.extend([(p, Push(Bc)), (p + 1, Pop(Bc)), (p + 2, Ret)]);
        certify(
            &code,
            at,
            &Contract {
                alignment,
                preserves: if keep { regs } else { &[] },
                calls: &sites,
                returns: (),
            },
        )
        .unwrap()
    }

    #[test]
    fn repeated_sites_and_shared_callees_charge_only_the_live_chain() {
        // PUSH BC / CALL 2000 / POP BC / CALL 2000 / RET.
        let root = certify(
            &[
                (0, Push(Bc)),
                (1, z80::Instruction::Call(0x2000)),
                (4, Pop(Bc)),
                (5, z80::Instruction::Call(0x2000)),
                (8, Ret),
            ],
            0,
            &Contract {
                alignment: 1,
                preserves: &[],
                returns: (),
                calls: &[3, 1].map(|input| program_analysis::frames::Call {
                    input,
                    target: 0x2000,
                    preserves: &[],
                    returns: (),
                }),
            },
        )
        .unwrap();
        let closure = verify_calls(&[
            body(0x2000, Some(0x4000), false, true, 1),
            root,
            body(0x4000, None, true, false, 1),
            body(0x3000, Some(0x4000), false, false, 1),
        ])
        .unwrap();
        assert_eq!(closure.peak(1), Some(8)); // BC, two PCs and leaf BC
        assert_eq!(closure.peak(3), Some(4));
        assert_eq!(closure.peak(4), None);
        let path = closure.chain(1).unwrap();
        assert_eq!(
            path.iter()
                .map(|s| (s.caller, s.input, s.callee))
                .collect::<Vec<_>>(),
            [(1, 1, 0), (0, 0, 2)]
        );
        assert_eq!(closure.chain(2).unwrap(), []);
    }

    #[test]
    fn missing_promises_cycles_and_weaker_alignment_are_not_bounds() {
        let a = || body(0, Some(0x100), false, true, 2);
        assert_eq!(
            verify_calls(&[a()]).unwrap_err(),
            CallError::Missing {
                caller: 0,
                input: 0
            }
        );
        assert!(matches!(
            verify_calls(&[a(), body(0x100, None, false, false, 1)]),
            Err(CallError::Contract(_))
        ));
        assert!(matches!(
            verify_calls(&[a(), body(0x100, None, true, false, 4)]),
            Err(CallError::Alignment(_))
        ));
        assert!(matches!(
            verify_calls(&[
                body(0, None, false, false, 1),
                body(2, None, true, false, 1)
            ]),
            Err(CallError::Layout(_))
        ));
        assert_eq!(
            verify_calls(&[
                body(0, Some(0x100), false, false, 1),
                body(0x100, Some(0), false, false, 1)
            ])
            .unwrap_err(),
            CallError::Recursion
        );
        assert_eq!(
            verify_calls::<z80::Z80, ByteRegister, ()>(&[]).unwrap_err(),
            CallError::Empty
        );
    }
}

#[cfg(feature = "m68000-core")]
#[test]
fn local_high_water_mark_and_call_depth_are_different() {
    use m68000::{AnalysisPoint as P, CodeLocation as Pc, PrivilegeMode::Supervisor};
    use program_analysis::frames::m68000::certify;
    let entry = |p| P::new(Pc::new(p), Supervisor);
    let body = |at, words: &[u16]| {
        let bytes: Vec<_> = words.iter().copied().flat_map(u16::to_be_bytes).collect();
        m68000::verify_placed_program(&bytes, Pc::new(at))
            .unwrap()
            .into_iter()
            .map(|p| (p.location, p.instruction))
            .collect::<Vec<_>>()
    };
    // LINK A6,#-28 / UNLK A6 / LINK A6,#-4 / JSR 2000.L / UNLK A6 / RTS
    let words = [
        0x4e56, 0xffe4, 0x4e5e, 0x4e56, 0xfffc, 0x4eb9, 0, 0x2000, 0x4e5e, 0x4e75,
    ];
    let contract = Contract {
        alignment: 8,
        preserves: &[],
        returns: (),
        calls: &[],
    };
    let caller = || {
        certify(
            &body(0x1000, &words),
            entry(0x1000),
            &Contract {
                calls: &[Call {
                    input: 3,
                    target: entry(0x2000),
                    returns: (),
                    preserves: &[m68000::Register::Address(m68000::AddressRegister::A6)],
                }],
                ..contract
            },
        )
        .unwrap()
    };
    let callee = |at, alignment| {
        certify(
            &body(at, &[0x4e56, 0xffec, 0x4e5e, 0x4e75]),
            entry(at),
            &Contract {
                alignment,
                preserves: &[m68000::Register::Address(m68000::AddressRegister::A6)],
                ..contract
            },
        )
        .unwrap()
    };
    let proof = claims(36, 24);
    proof.check(&[caller(), callee(0x2000, 4)]).unwrap();
    assert!(proof.check(&[caller(), callee(0x2000, 8)]).is_err());
    assert_eq!(caller().local().peak, 32);
    let costs = verify_calls(&[caller(), callee(0x2000, 4)]).unwrap();
    assert_eq!(costs.peak(0), Some(36));
    assert_eq!(costs.chain(0).unwrap()[0].depth, 8);
    // Aligned to 8 before JSR does not imply alignment to 8 after pushing a PC.
    assert!(matches!(
        verify_calls(&[caller(), callee(0x2000, 8)]),
        Err(CallError::Alignment(_))
    ));
    assert!(matches!(
        verify_calls(&[callee(0x2000, 2), callee(0x0100_2000, 2)]),
        Err(CallError::Layout(_))
    ));
}

#[cfg(feature = "w65c816")]
#[test]
fn long_return_bank_counts_towards_the_emulation_page() {
    use program_analysis::frames::w65c816::certify;
    use w65c816::{
        AnalysisPoint as P, CodeLocation as Pc, CpuMode,
        ReturnAddressRule::{LongSubroutine as Long, Subroutine as Short},
    };
    let mode = CpuMode::Emulation;
    let at = |bank, pc| P::new(Pc::new(bank, pc), mode);
    let code = |bank, bytes: &[u8]| {
        let mut ops = Vec::new();
        let mut offset = 0;
        while offset < bytes.len() {
            let i = w65c816::decode_bytes(&bytes[offset..], mode.widths()).unwrap();
            ops.push((Pc::new(bank, 0x1000 + offset as u16), i.instruction));
            offset += i.len;
        }
        ops
    };
    let base = Contract {
        alignment: 1,
        preserves: &[],
        calls: &[],
        returns: Short,
    };
    let caller = || {
        certify(
            &code(1, &[0x22, 0, 0x10, 2, 0x60]),
            at(1, 0x1000),
            &Contract {
                calls: &[Call {
                    input: 0,
                    target: at(2, 0x1000),
                    returns: Long,
                    preserves: &[],
                }],
                ..base
            },
        )
        .unwrap()
    };
    let leaf = |count, returns| {
        let bytes = [
            vec![0x48; count],
            vec![0x68; count],
            vec![if returns == Long { 0x6b } else { 0x60 }],
        ]
        .concat();
        certify(
            &code(2, &bytes),
            at(2, 0x1000),
            &Contract { returns, ..base },
        )
        .unwrap()
    };
    use program_analysis::frames::CallCertificateError::Calls;
    claims(253, 250)
        .check(&[caller(), leaf(250, Long)])
        .unwrap();
    assert!(matches!(
        claims(254, 251).check(&[caller(), leaf(251, Long)]),
        Err(Calls(CallError::Capacity(_)))
    ));
    assert!(matches!(
        claims(4, 1).check(&[caller(), leaf(1, Short)]),
        Err(Calls(CallError::Contract(_)))
    ));
    assert_eq!(
        verify_calls(&[caller(), leaf(250, Long)]).unwrap().peak(0),
        Some(253)
    );
    assert!(matches!(
        verify_calls(&[caller(), leaf(251, Long)]),
        Err(CallError::Capacity(_))
    ));
    assert!(matches!(
        verify_calls(&[caller(), leaf(1, Short)]),
        Err(CallError::Contract(_))
    ));
}

#[cfg(feature = "arm7tdmi")]
#[test]
fn arm_calls_select_the_callee_bank_and_do_not_push_a_record() {
    use arm7tdmi::{
        AnalysisPoint as P,
        ExecutionState::Arm,
        ProcessorMode::{Fiq, Irq},
    };
    use program_analysis::frames::arm::certify_arm7;
    let decode = |p, words: &[u32]| {
        words
            .iter()
            .enumerate()
            .map(|(i, w)| {
                (
                    p + 4 * i as u32,
                    arm7tdmi::decode_arm_bytes(&w.to_le_bytes()).unwrap(),
                )
            })
            .collect::<Vec<_>>()
    };
    let c = Contract {
        alignment: 8,
        preserves: &[],
        returns: Arm,
        calls: &[],
    };
    let caller = || {
        certify_arm7(
            &decode(0x1000, &[0xe92d_4010, 0xeb00_03fd, 0xe8bd_8010]),
            P::arm(0x1000, Irq),
            &Contract {
                calls: &[Call {
                    input: 1,
                    target: P::arm(0x2000, Irq),
                    preserves: &[],
                    returns: Arm,
                }],
                ..c
            },
        )
        .unwrap()
    };
    let leaf = |mode| {
        certify_arm7(
            &decode(0x2000, &[0xe92d_4010, 0xe8bd_8010]),
            P::arm(0x2000, mode),
            &c,
        )
        .unwrap()
    };
    let proof = claims(16, 8);
    proof.check(&[caller(), leaf(Irq)]).unwrap();
    assert!(matches!(
        proof.check(&[caller(), leaf(Fiq)]),
        Err(program_analysis::frames::CallCertificateError::Calls(
            CallError::Missing { .. }
        ))
    ));
    assert_eq!(
        verify_calls(&[caller(), leaf(Irq)]).unwrap().peak(0),
        Some(16)
    );
    assert!(matches!(
        verify_calls(&[caller(), leaf(Fiq)]),
        Err(CallError::Missing { .. })
    ));
}

#[cfg(feature = "arm946e-s")]
#[test]
fn interworking_requires_the_original_caller_state() {
    use arm7tdmi::{
        AnalysisPoint as P,
        ExecutionState::{Arm, Thumb},
        ProcessorMode::Irq,
    };
    use program_analysis::frames::arm::{certify_arm946, certify_thumb946};
    let c = Contract {
        alignment: 8,
        preserves: &[],
        returns: Arm,
        calls: &[],
    };
    let caller = || {
        certify_arm946(
            &[0xe92d_4010u32, 0xfa00_03fd, 0xe8bd_8010]
                .into_iter()
                .enumerate()
                .map(|(i, w)| {
                    (
                        0x1000 + 4 * i as u32,
                        arm946e_s::decode_arm_bytes(&w.to_le_bytes()).unwrap(),
                    )
                })
                .collect::<Vec<_>>(),
            P::arm(0x1000, Irq),
            &Contract {
                calls: &[Call {
                    input: 1,
                    target: P::thumb(0x2000, Irq),
                    preserves: &[],
                    returns: Arm,
                }],
                ..c
            },
        )
        .unwrap()
    };
    let leaf = |returns| {
        certify_thumb946(
            &[
                (
                    0x2000,
                    arm946e_s::decode_thumb_bytes(&[0x10, 0xb5]).unwrap(),
                ),
                (
                    0x2002,
                    arm946e_s::decode_thumb_bytes(&[0x10, 0xbd]).unwrap(),
                ),
            ],
            P::thumb(0x2000, Irq),
            &Contract { returns, ..c },
        )
        .unwrap()
    };
    let routines = [caller(), leaf(Arm)];
    let costs = verify_calls(&routines).unwrap();
    assert_eq!(costs.peak(0), Some(16));
    let image = [
        0x10, 0x40, 0x2d, 0xe9, 0xfd, 0x03, 0x00, 0xfa, 0x10, 0x80, 0xbd, 0xe8, 0x10, 0xb5, 0x10,
        0xbd,
    ];
    let map = |pc: u32| match pc {
        0x1000..=0x100b => Some((pc - 0x1000) as usize),
        0x2000..=0x2003 => Some((pc - 0x2000 + 12) as usize),
        _ => None,
    };
    costs.check_output(&image, map).unwrap();
    let mut changed = image;
    changed[15] = 0xb5;
    assert!(
        claims(16, 8)
            .check(&routines)
            .unwrap()
            .check_output(&changed, map)
            .is_err()
    );
    assert!(matches!(
        verify_calls(&[caller(), leaf(Thumb)]),
        Err(CallError::Contract(_))
    ));
}
