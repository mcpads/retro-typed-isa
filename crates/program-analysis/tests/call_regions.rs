//! Caller operands come from the verified normal-return edge and all other
//! reachable predecessors. A callee contract alone cannot create that edge.
use program_analysis::{RegisterValue::*, calls::*};

#[test]
fn local_routes_and_a_terminal_jsr_share_the_checked_sh4_profile() {
    use sh4::{GeneralRegisterLocation::Primary, Location::General, Register, Sh4Profile};
    fn check<
        S: CallProfile<
                Instruction = sh4::Instruction,
                Location = sh4::Location,
                SemanticError = sh4::SemanticError,
            > + Sh4Profile,
    >() {
        let code = |pc, words: &[u16]| {
            words
                .iter()
                .enumerate()
                .map(|(i, &word)| (pc + 2 * i as u32, sh4::decode_word(word, S::FPSCR).unwrap()))
                .collect::<Vec<_>>()
        };
        let leaf = code(64, &[0x000b, 0x0009]);
        let verified = VerifiedCallees::<S>::verify(
            &[Function::new(64, &leaf, Contract::default())],
            4,
            &[],
            |_| false,
        )
        .unwrap();
        // Jump via R0, reuse it in the slot for the callee, then
        // overwrite it again in the call slot.
        let mut caller = code(0, &[0xe010, 0x402b, 0xe040]);
        caller.extend(code(16, &[0x400b, 0xe00c]));
        let run = |jump| {
            verified.verify_region(
                Function::new(0, &caller, Contract::default())
                    .with_local_jumps(&[(2, jump)])
                    .with_indirect_calls(&[(16, 64)]),
                RegionExit::Call {
                    site: 16,
                    resume: 20,
                },
                &[],
                |_| false,
            )
        };
        let proof = run(16).unwrap();
        let r0 = General(Primary(Register::R0));
        assert_eq!(proof.operands(16).unwrap().get(&r0), Constant(64));
        assert_eq!(proof.inputs(16).unwrap().registers().get(&r0), Constant(12));
        assert!(run(18).is_err());
    }
    check::<sh4::Sh4Pr0Sz0>();
    check::<sh4::Sh4Pr0Sz1>();
    check::<sh4::Sh4Pr1Sz0>();
    check::<sh4::Sh4Pr1Sz1>();
}

#[test]
fn an_aligned_fmov_does_not_prove_a_region_under_reserved_fpscr() {
    use sh4::{Sh4Pr0Sz1, Sh4Pr1Sz1, Sh4Profile};

    let op = sh4::decode_word(0xf218, Sh4Pr0Sz1::FPSCR).unwrap();
    let check = |fpscr| {
        verify_sh4_region(
            Region {
                entry: 0,
                code: &[(0, op)],
                continuation: 2,
            },
            &[],
            fpscr,
            4,
            &[],
            |_| false,
        )
    };
    check(Sh4Pr0Sz1::FPSCR).unwrap();
    assert!(check(Sh4Pr1Sz1::FPSCR).is_err());
}

#[test]
fn sh4_uses_the_post_slot_input_and_checks_the_callee_return_slot() {
    use sh4::{
        FpscrState, FpuPrecision, FpuTransferSize, GeneralRegisterLocation::Primary,
        Instruction::*, Location::General, Register as R,
    };
    let base = General(Primary(R::R12));
    let result = General(Primary(R::R0));
    let caller = [
        (
            0,
            MovLPcRel {
                rn: R::R12,
                disp: 15,
            },
        ),
        (2, Bsr { disp: 13 }),
        (4, AddImm { imm: 4, rn: R::R12 }),
        (
            6,
            MovLLoad {
                rm: R::R12,
                rn: R::R0,
            },
        ),
        (
            8,
            MovLDispStore {
                rm: R::R0,
                rn: R::R12,
                disp: 1,
            },
        ),
    ];
    let region = Region {
        entry: 0,
        code: &caller,
        continuation: 10,
    };
    let contract = Contract {
        preserves: &[base],
        ..Default::default()
    };
    let pool = [(0x40, 0x1020_3040u32.to_le_bytes())];
    for precision in [FpuPrecision::Single, FpuPrecision::Double] {
        for size in [FpuTransferSize::Single, FpuTransferSize::Pair] {
            let fpscr = FpscrState::new(precision, size);
            let check = |slot, contract, allow| {
                let leaf = [(0x20, Rts), (0x22, slot)];
                verify_sh4_region(
                    region,
                    &[Function::new(0x20, &leaf, contract)],
                    fpscr,
                    4,
                    &pool,
                    |store| allow && store.pc == 8 && store.entry == 0,
                )
            };
            let proof = check(Nop, contract, true).unwrap();
            assert_eq!(
                proof.graph.calls(0).unwrap(),
                &[Call {
                    site: 2,
                    target: 0x20,
                    depth: 0
                }]
            );
            assert_eq!(proof.graph.stack(0).unwrap().bound(), Some(0));
            assert_eq!(proof.operands(4).unwrap().get(&base), Constant(0x1020_3040));
            assert_eq!(proof.operands(6).unwrap().get(&base), Constant(0x1020_3044));
            assert_eq!(proof.operands(8).unwrap().get(&base), Constant(0x1020_3044));
            assert_eq!(proof.operands(8).unwrap().get(&result), Unknown);
            assert!(proof.operands(0x20).is_none() && proof.operands(10).is_none());
            assert!(check(MovImm { imm: 1, rn: R::R12 }, contract, true).is_err());
            assert!(check(Nop, contract, false).is_err());
            let volatile = check(Nop, Contract::default(), true).unwrap();
            assert_eq!(volatile.operands(6).unwrap().get(&base), Unknown);
        }
    }
}

#[test]
fn sh2_rechecks_the_use_when_another_arm_bypasses_the_call() {
    use sh2::{Instruction::*, Location::Register as Gpr, Register as R};
    let base = Gpr(R::R3);
    let leaf = [(32, Rts), (34, Nop)];
    let preserves = [base];
    let functions = [Function::new(
        32,
        &leaf,
        Contract {
            preserves: &preserves,
            ..Default::default()
        },
    )];
    let check = |initial| {
        let caller = [
            (
                0,
                MovImm {
                    imm: initial,
                    rn: R::R3,
                },
            ),
            (2, Bt { disp: 1 }), // Directly to 8, without going through the slot.
            (4, Bsr { disp: 12 }),
            (6, MovImm { imm: 64, rn: R::R3 }),
            (
                8,
                MovWLoad {
                    rm: R::R3,
                    rn: R::R0,
                },
            ),
        ];
        let proof = verify_sh2_region(
            Region {
                entry: 0,
                code: &caller,
                continuation: 10,
            },
            &functions,
            4,
            &[],
            |_| false,
        )
        .unwrap();
        proof.operands(8).unwrap().get(&base).constant()
    };
    assert_eq!(check(64), Some(64));
    assert_eq!(check(66), None);
}

#[test]
fn loop_arrivals_weaken_an_already_observed_operand() {
    use sh2::{Instruction::*, Location::Register as Gpr, Register as R};
    let base = Gpr(R::R3);
    let leaf = [(32, Rts), (34, Nop)];
    let preserves = [base];
    let callee = Function::new(
        32,
        &leaf,
        Contract {
            preserves: &preserves,
            ..Default::default()
        },
    );
    let code = [
        (0, MovImm { imm: 64, rn: R::R3 }),
        (2, Bsr { disp: 13 }),
        (4, Nop),
        (
            6,
            MovWLoad {
                rm: R::R3,
                rn: R::R0,
            },
        ),
        (8, MovImm { imm: 66, rn: R::R3 }),
        (10, Bt { disp: -4 }), // Back to the load, bypassing the call.
        (12, Nop),
    ];
    let proof = verify_sh2_region(
        Region {
            entry: 0,
            code: &code,
            continuation: 14,
        },
        &[callee],
        4,
        &[],
        |_| false,
    )
    .unwrap();
    assert_eq!(proof.operands(6).unwrap().get(&base).constant(), None);
}

#[test]
fn no_summary_for_unknown_targets_broken_links_or_overlapping_placement() {
    use sh2::{Instruction::*, Register as R};
    let leaf = [(32, Rts), (34, Nop)];
    let closed = [Function::new(32, &leaf, Contract::default())];
    let call = Bsr { disp: 14 };
    let check = |op, slot, functions: &[_], literals: &[_]| {
        let code = [(0, op), (2, slot), (4, Nop)];
        verify_sh2_region(
            Region {
                entry: 0,
                code: &code,
                continuation: 6,
            },
            functions,
            4,
            literals,
            |_| false,
        )
    };
    check(call, Nop, &closed, &[]).unwrap();
    assert!(check(call, Nop, &[], &[]).is_err());
    assert!(
        check(
            call,
            Nop,
            &[Function::external(32, Contract::default())],
            &[]
        )
        .is_err()
    );
    assert!(check(Bsr { disp: 15 }, Nop, &closed, &[]).is_err());
    assert!(check(Jsr { rm: R::R1 }, Nop, &closed, &[]).is_err());
    assert!(check(call, LdsPr { rm: R::R1 }, &closed, &[]).is_err());
    assert!(check(call, AddImm { rn: R::SP, imm: -4 }, &closed, &[]).is_err());
    assert!(check(call, Nop, &closed, &[(4, [0; 4])]).is_err());
    assert!(check(call, Nop, &closed, &[(32, [0; 4])]).is_err());
    // Even an unused definition cannot claim the caller's continuation.
    let code = [(0, Nop), (2, Nop)];
    let region = Region {
        entry: 0,
        code: &code,
        continuation: 4,
    };
    let other = [(4, Rts), (6, Nop)];
    assert!(
        verify_sh2_region(
            region,
            &[Function::new(4, &other, Contract::default())],
            4,
            &[],
            |_| false
        )
        .is_err()
    );
    assert!(verify_sh2_region(region, &[], 4, &[(4, [0; 4])], |_| false).is_err());
    // The caller has no subroutine return. Even a definition with an
    // otherwise valid frame and link cannot call the region as a function.
    let reenter = [
        (32, StsLPr { rn: R::SP }),
        (34, Bsr { disp: -19 }),
        (36, Nop),
        (38, LdsLPr { rm: R::SP }),
        (40, Rts),
        (42, Nop),
    ];
    let error = verify_sh2_region(
        region,
        &[Function::new(32, &reenter, Contract::default())],
        4,
        &[],
        |_| false,
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("undeclared callee or detour"),
        "{error}"
    );
}

#[test]
fn psx_applies_arguments_and_returns_and_blocks_delayed_results() {
    use psx_r3000a::{Instruction as I, Location::Gpr, Register as R};
    let assign = |rt, immediate| I::Addiu {
        rt,
        rs: R::ZERO,
        immediate,
    };
    let read = |base| I::Lw {
        rt: R::T0,
        base,
        offset: 0,
    };
    let leaf = [(64, I::Jr { rs: R::RA }), (68, assign(R::V0, 48))];
    let functions = [Function::new(
        64,
        &leaf,
        Contract {
            requires: &[(Gpr(R::A0), 1..=2)],
            returns: &[(Gpr(R::V0), Constant(48))],
            ..Default::default()
        },
    )];
    let check = |slot, last| {
        let code = [
            (0, I::Jal { target: 64 }),
            (4, slot),
            (8, read(R::V0)),
            (12, last),
        ];
        verify_psx_region(
            Region {
                entry: 0,
                code: &code,
                continuation: 16,
            },
            &functions,
            4,
            &[],
            |_| false,
        )
    };
    let proof = check(assign(R::A0, 2), I::nop()).unwrap();
    assert_eq!(proof.operands(8).unwrap().get(&Gpr(R::V0)), Constant(48));
    assert_eq!(proof.operands(12).unwrap().get(&Gpr(R::T0)), Unknown);
    assert!(check(assign(R::A0, 3), I::nop()).is_err());
    assert!(check(read(R::T1), I::nop()).is_err());
    assert!(check(assign(R::A0, 1), read(R::T1)).is_err());
    assert!(
        check(
            assign(R::A0, 1),
            I::Addu {
                rd: R::V0,
                rs: R::T0,
                rt: R::ZERO
            }
        )
        .is_err()
    );
}
