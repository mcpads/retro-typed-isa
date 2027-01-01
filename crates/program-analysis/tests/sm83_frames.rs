use program_analysis::calls::sm83::{Call, Contract, Origin as O, Proof, verify};
use sm83::{
    ByteOperand as B, ByteRegister as R, Condition, IndirectAddress, Instruction as I, Register16,
    RestartVector, StackRegister as S,
};

fn placed(ops: &[I]) -> Vec<(u16, I)> {
    let mut pc = 0x4000;
    ops.iter()
        .map(|&op| {
            let site = pc;
            pc += op.encoded_len() as u16;
            (site, op)
        })
        .collect()
}

fn routine() -> Contract<'static> {
    Contract {
        stack_bytes: 2,
        return_offset: Some(0),
        ..Contract::default()
    }
}

fn check(
    ops: &[I],
    contract: &Contract<'_>,
) -> Result<Proof, program_analysis::calls::sm83::Error> {
    verify(&placed(ops), 0x4000, contract, |_, _| false)
}

#[test]
fn instruction_view_preserves_returns_and_rejects_partial_intervals_up_front() {
    let body = [
        I::Load8Immediate(B::B, 9),
        I::ReturnIf(Condition::Z),
        I::JumpRelativeIf(Condition::C, 1),
        I::Nop,
        I::Return,
    ];
    let p = check(&body, &routine()).unwrap();
    let mut steps = p.instructions(0x4000..0x4007).unwrap();
    let ret = steps.nth(1).unwrap();
    assert_eq!(
        (ret.pc, ret.instruction),
        (0x4002, I::ReturnIf(Condition::Z))
    );
    assert_eq!(ret.frame.register(R::B), Some(O::Constant(9)));
    assert_eq!(ret.branch_target(), None);
    assert_eq!(steps.next().unwrap().branch_target(), Some(0x4006));
    // A jump would enter the last instruction from outside the interval.
    assert!(p.instructions(0x4005..0x4007).is_err());
    assert!(p.instructions(0x4000..0x4004).is_err());
    let inline = check(
        &[I::Nop],
        &Contract {
            continuations: &[0x4001],
            ..Contract::default()
        },
    )
    .unwrap();
    assert!(inline.instructions(0x4000..0x4002).is_err());
}

#[test]
fn saving_a_word_for_later_does_not_restore_the_live_pair() {
    let mut ops = [
        I::Push(S::Bc),
        I::Push(S::Hl),
        I::Load8Immediate(B::A, 4),
        I::Load16Immediate(Register16::Hl, 0x5374),
        I::Restart(RestartVector::H00),
        I::Pop(S::Hl),
        I::Pop(S::Bc),
        I::Push(S::Bc),
    ];
    let c = Contract {
        calls: &[Call {
            site: 0x4007,
            target: 0,
            stack_results: 0,
        }],
        continuations: &[0x400b],
        ..Contract::default()
    };
    let ok = check(&ops, &c).unwrap();
    let exit = ok.before(0x400b).unwrap();
    assert_eq!(ok.peak_bytes(), 6);
    assert_eq!(exit.depth(), 2);
    assert_eq!(exit.stack(0), Some(O::Input(R::C)));
    assert_eq!(exit.stack(1), Some(O::Input(R::B)));
    for r in [R::H, R::L, R::B, R::C] {
        assert_eq!(exit.register(r), Some(O::Input(r)));
    }
    ops[6..].fill(I::Nop);
    let missing = check(&ops, &c).unwrap();
    let exit = missing.before(0x400b).unwrap();
    assert_eq!(exit.depth(), 2);
    assert_eq!(exit.stack(0), Some(O::Input(R::C)));
    assert_eq!(exit.register(R::C), Some(O::Result(0x4007, R::C)));
}

#[test]
fn joins_require_equal_depth_and_keep_only_shared_origins() {
    let mut ops = [
        I::Push(S::Bc),
        I::JumpIf(Condition::Z, 0x4005),
        I::Nop,
        I::Pop(S::Bc),
        I::JumpIf(Condition::Nz, 0x400a),
        I::Load8(B::C, B::D),
        I::Return,
    ];
    let p = check(&ops, &routine()).unwrap();
    let exit = p.before(0x400a).unwrap();
    assert_eq!(exit.register(R::B), Some(O::Input(R::B)));
    assert_eq!(exit.register(R::C), None);
    ops[2] = I::Push(S::Hl);
    assert!(check(&ops, &routine()).is_err());
    ops[2] = I::Pop(S::Bc);
    assert!(check(&ops, &routine()).is_err());
}

#[test]
fn a_back_edge_weakens_the_first_arrival_without_losing_a_saved_byte() {
    let ops = [
        I::Push(S::Bc),
        I::JumpIf(Condition::Z, 0x4008),
        I::Load8(B::C, B::D),
        I::Jump(0x4001),
        I::Pop(S::Bc),
        I::Return,
    ];
    let p = check(&ops, &routine()).unwrap();
    for pc in [0x4001, 0x4008] {
        let at = p.before(pc).unwrap();
        assert_eq!(at.register(R::C), None);
        assert_eq!(at.stack(0), Some(O::Input(R::C)));
    }
    let at = p.before(0x4009).unwrap();
    assert_eq!(at.register(R::C), Some(O::Input(R::C)));
    assert_eq!(p.peak_bytes(), 2);
}

#[test]
fn sp_relative_writes_do_not_follow_the_stack_when_another_pair_is_pushed() {
    let c = Contract {
        stack_bytes: 5,
        writable: &[2, 3],
        ..routine()
    };
    let mut ops = [
        I::Push(S::Bc),
        I::LoadHlFromSpPlus(4),
        I::Push(S::De),
        I::LoadIndirectFromA(IndirectAddress::HlIncrement),
        I::Load8(B::IndirectHl, B::C),
        I::Pop(S::De),
        I::Pop(S::Bc),
        I::Return,
    ];
    let p = check(&ops, &c).unwrap();
    let exit = p.before(0x4008).unwrap();
    assert_eq!(exit.stack(2), Some(O::Input(R::A)));
    assert_eq!(exit.stack(3), Some(O::Input(R::C)));
    assert_eq!(exit.stack(4), Some(O::Stack(4)));
    // After the second PUSH, the old SP-1 addresses the saved D.
    // That is a legal private write, but POP can no longer recover D.
    ops[1] = I::LoadHlFromSpPlus(-1);
    let p = check(&ops, &c).unwrap();
    let exit = p.before(0x4008).unwrap();
    assert_eq!(exit.register(R::D), Some(O::Input(R::A)));
    assert_eq!(exit.register(R::E), Some(O::Input(R::E)));
    for offset in [-3, 2, 3, 5, 6, 7] {
        ops[1] = I::LoadHlFromSpPlus(offset);
        assert!(check(&ops, &c).is_err(), "offset {offset}");
    }
}

#[test]
fn recover_an_incoming_word_and_reject_return_slot_access_or_wrong_depth() {
    let c = Contract {
        stack_bytes: 4,
        return_offset: Some(2),
        ..Contract::default()
    };
    let ops = [
        I::LoadHlFromSpPlus(0),
        I::LoadAFromIndirect(IndirectAddress::HlIncrement),
        I::Load8(B::H, B::IndirectHl),
        I::Load8(B::L, B::A),
        I::Pop(S::Bc),
        I::Return,
    ];
    let p = check(&ops, &c).unwrap();
    let ret = p.before(0x4006).unwrap();
    assert_eq!(ret.register(R::L), Some(O::Stack(0)));
    assert_eq!(ret.register(R::H), Some(O::Stack(1)));
    assert_eq!(ret.register(R::C), Some(O::Stack(0)));
    assert_eq!(ret.stack(0), Some(O::Stack(2)));
    assert!(check(&[I::Return], &c).is_err());
    assert!(
        check(
            &[I::Pop(S::De), I::Pop(S::Bc), I::Push(S::Bc), I::Return],
            &c
        )
        .is_err()
    );
    for offset in [2, 3, 4] {
        let invalid = Contract {
            writable: &[offset],
            ..c
        };
        assert!(check(&ops, &invalid).is_err());
    }
}

#[test]
fn all_exits_and_calls_must_belong_to_the_placed_inventory() {
    let op = I::JumpIf(Condition::Z, 0x5000);
    let exits = Contract {
        continuations: &[0x5000, 0x4003],
        ..Contract::default()
    };
    assert!(check(&[op], &exits).is_ok());
    for list in [
        &[0x5000][..],
        &[0x4003],
        &[0x5000, 0x4003, 0x4004],
        &[0x4001, 0x4003],
    ] {
        assert!(
            check(
                &[op],
                &Contract {
                    continuations: list,
                    ..exits
                }
            )
            .is_err()
        );
    }
    let call = Call {
        site: 0x4000,
        target: 0x20,
        stack_results: 0,
    };
    for (site, target) in [(0x4001, 0x20), (0x4000, 0x21), (0x4000, 0x4001)] {
        let bad = Contract {
            calls: &[Call {
                site,
                target,
                ..call
            }],
            ..routine()
        };
        assert!(check(&[I::Call(0x20), I::Return], &bad).is_err());
    }
    for bad in [
        I::LoadSpFromHl,
        I::AddSp(2),
        I::JumpHl,
        I::ReturnFromInterrupt,
        I::CallIf(Condition::C, 0x20),
        I::Load8(B::IndirectHl, B::IndirectHl),
        I::LoadAddressFromA(0xc000),
    ] {
        assert!(check(&[bad, I::Return], &routine()).is_err(), "{bad:?}");
    }
    assert!(
        verify(
            &[(0xffff, I::Nop)],
            0xffff,
            &Contract {
                continuations: &[0],
                ..Contract::default()
            },
            |_, _| false
        )
        .is_err()
    );
}

#[test]
fn conditional_return_checks_both_the_taken_and_fallthrough_frames() {
    let ret = I::ReturnIf(Condition::Z);
    let p = check(&[ret, I::Push(S::Bc), I::Pop(S::Bc), I::Return], &routine()).unwrap();
    assert_eq!(p.before(0x4000).unwrap().stack(1), Some(O::Stack(1)));
    assert_eq!(
        p.before(0x4003).unwrap().register(R::C),
        Some(O::Input(R::C))
    );
    for ops in [
        vec![I::Push(S::Bc), ret, I::Pop(S::Bc), I::Return],
        vec![ret, I::Push(S::Bc), I::Return],
        vec![ret],
        vec![ret, I::Jump(0x4000)],
    ] {
        assert!(check(&ops, &routine()).is_err());
    }
    let declared = Contract {
        calls: &[Call {
            site: 0x4000,
            target: 0x20,
            stack_results: 0,
        }],
        ..routine()
    };
    assert!(check(&[I::CallIf(Condition::Z, 0x20), I::Return], &declared).is_err());
}

#[test]
fn a_pop_then_push_can_only_restore_or_replace_granted_argument_bytes() {
    let c = Contract {
        stack_bytes: 4,
        return_offset: Some(2),
        ..Contract::default()
    };
    let mut ops = [
        I::Pop(S::Bc),
        I::Nop,
        I::Push(S::Bc),
        I::Pop(S::De),
        I::Return,
    ];
    assert!(check(&ops, &c).is_ok());
    ops[1] = I::Load8(B::C, B::A);
    assert!(check(&ops, &c).is_err());
    let output = Contract {
        writable: &[0],
        ..c
    };
    let p = check(&ops, &output).unwrap();
    assert_eq!(
        p.before(0x4004).unwrap().register(R::E),
        Some(O::Input(R::A))
    );
    ops[2] = I::Push(S::Hl);
    assert!(check(&ops, &output).is_err());
}

#[test]
fn joined_stack_addresses_cannot_be_reclassified_as_disjoint_memory() {
    let mut ops = [
        I::Push(S::Bc),
        I::LoadHlFromSpPlus(0),
        I::JumpIf(Condition::Z, 0x4008),
        I::LoadHlFromSpPlus(1),
        I::Load8(B::IndirectHl, B::A),
        I::Pop(S::Bc),
        I::Return,
    ];
    let run = |ops: &[I]| verify(&placed(ops), 0x4000, &routine(), |_, _| true);
    assert!(
        run(&ops)
            .unwrap_err()
            .to_string()
            .contains("ambiguous stack address")
    );
    ops[3] = I::LoadHlFromSpPlus(0);
    let p = run(&ops).unwrap();
    assert_eq!(
        p.before(0x400a).unwrap().register(R::C),
        Some(O::Input(R::A))
    );
}

#[test]
fn pop_af_drops_the_low_nibble_and_never_recovers_a_full_input_byte() {
    let mut ops = [
        I::Push(S::Bc),
        I::Pop(S::Af),
        I::Push(S::Af),
        I::Pop(S::De),
        I::Return,
    ];
    let p = check(&ops, &routine()).unwrap();
    let last = p.before(0x4004).unwrap();
    assert_eq!(last.register(R::D), Some(O::Input(R::B)));
    assert_eq!(last.register(R::E), None);
    ops[0] = I::Push(S::Af);
    let p = check(&ops, &routine()).unwrap();
    assert_eq!(p.before(0x4004).unwrap().register(R::E), Some(O::Flags));
    let mut constant = vec![I::Load8Immediate(B::C, 0x5f)];
    ops[0] = I::Push(S::Bc);
    constant.extend(ops);
    let p = check(&constant, &routine()).unwrap();
    assert_eq!(
        p.before(0x4006).unwrap().register(R::E),
        Some(O::Constant(0x50))
    );
}

#[test]
fn only_the_declared_call_output_can_replace_a_stack_byte() {
    let ops = [I::Push(S::Af), I::Call(0x22), I::Pop(S::Af), I::Return];
    for n in 0..=4 {
        let c = Contract {
            calls: &[Call {
                site: 0x4001,
                target: 0x22,
                stack_results: n,
            }],
            ..routine()
        };
        let result = check(&ops, &c);
        if n > 2 {
            assert!(result.is_err());
            continue;
        }
        let p = result.unwrap();
        assert_eq!(p.peak_bytes(), 4);
        let out = p.before(0x4005).unwrap();
        assert_eq!(
            out.register(R::A),
            Some(if n == 2 {
                O::ResultByte(0x4001, 1)
            } else {
                O::Input(R::A)
            })
        );
        assert_eq!(out.flags(), (n == 0).then_some(O::Flags));
    }
    assert!(check(&ops, &routine()).is_err());
}
