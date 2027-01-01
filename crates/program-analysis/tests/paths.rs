use program_analysis::RegisterProfile;
use psx_r3000a::{Instruction as P, PsxR3000A as Psx, Register as R};
use sh2::{Instruction as H, Sh2};
use typed_isa_core::{FlowError, FlowGraph, PathAction::*, PathError};

#[test]
fn call_summary_follows_the_slot_and_is_private_to_the_check() {
    // Inventory order differs from both addresses and discovery order.
    let code = [
        (12, P::nop()),
        (4, P::nop()),
        (8, P::Jr { rs: R::RA }),
        (0, P::Jal { target: 80 }),
    ];
    let ordinary = FlowGraph::<Psx>::propagate_with_slots(&code, 0, Psx::slot).unwrap();
    assert_eq!(ordinary.facts().instructions().len(), 2);
    assert_eq!(ordinary.opaque_exits().collect::<Vec<_>>(), [1]);

    FlowGraph::<Psx>::verify_paths(&code, 0, Psx::slot, false, |step, called| {
        Ok::<_, &str>(match (step.index, step.slot_owner, step.successors) {
            (3, None, [1]) if !*called => Continue,
            (1, Some(3), [2]) if !*called => {
                *called = true;
                ResumeCall
            }
            (2, None, [0]) if *called => Continue,
            (0, Some(2), []) if *called => Exit,
            _ => return Err("unexpected edge or state"),
        })
    })
    .unwrap();

    let check = |acknowledge_call| {
        FlowGraph::<Psx>::verify_paths(&code, 0, Psx::slot, (), |step, _| {
            Ok::<_, &str>(match step.index {
                1 if acknowledge_call => ResumeCall,
                _ => Continue,
            })
        })
    };
    assert!(matches!(
        check(false),
        Err(PathError::Action(1, ResumeCall))
    ));
    assert!(matches!(check(true), Err(PathError::Action(0, Exit))));
}

#[test]
fn only_unconditional_external_direct_calls_can_resume() {
    for op in [
        P::Jal { target: 0 },
        P::Jalr {
            rd: R::RA,
            rs: R::T0,
        },
        P::Bgezal {
            rs: R::A0,
            target: 80,
        },
    ] {
        let code = [(0, op), (4, P::nop())];
        let result = FlowGraph::<Psx>::verify_paths(&code, 0, Psx::slot, (), |step, _| {
            Ok::<_, &str>(if step.index == 0 {
                Continue
            } else {
                ResumeCall
            })
        });
        assert!(matches!(result, Err(PathError::Unsupported(1))));
    }
    let call = [(0, P::Jal { target: 80 }), (4, P::nop())];
    let check = |code: &[(u32, P)]| {
        FlowGraph::<Psx>::verify_paths(code, 0, Psx::slot, (), |step, _| {
            Ok::<_, &str>(if step.index == 0 { Continue } else { Exit })
        })
    };
    assert!(matches!(check(&call), Err(PathError::Outside(1))));
    assert!(matches!(
        check(&call[..1]),
        Err(PathError::Flow(FlowError::MissingSlot(0)))
    ));
    assert!(matches!(
        check(&[(0, P::Syscall { code: 0 })]),
        Err(PathError::Unsupported(0))
    ));
}

#[test]
fn both_branch_arms_inherit_the_slot_and_must_agree_at_return() {
    let code = [
        (0x100, H::Bts { disp: 1 }),
        (0x102, H::Nop),
        (0x104, H::Nop),
        (0x106, H::Rts),
        (0x108, H::Nop),
    ];
    let check = |drop_on_one_arm| {
        FlowGraph::<Sh2>::verify_paths(&code, 0x100, Sh2::slot, false, |step, saved| {
            match step.index {
                1 => *saved = true,
                2 if drop_on_one_arm => *saved = false,
                4 if *saved => return Ok(Exit),
                4 => return Err("missing save"),
                _ => {}
            }
            Ok(Continue)
        })
    };
    check(false).unwrap();
    assert!(matches!(check(true), Err(PathError::Conflict(3))));
}

#[test]
fn each_delayed_branch_edge_refines_its_own_post_slot_state() {
    // Both sides have distinct exits and never join. Refining one side
    // must not change the state observed on the other, in either order.
    let code = [
        (0x100, H::Bts { disp: 2 }),
        (0x102, H::Nop),
        (0x104, H::Rts),
        (0x106, H::Nop),
        (0x108, H::Rts),
        (0x10a, H::Nop),
    ];
    let exits = std::cell::Cell::new(0);
    FlowGraph::<Sh2>::verify_paths_with_policy(
        &code,
        0x100,
        Sh2::slot,
        Vec::new(),
        |_, _| None,
        typed_isa_core::PathPolicy {
            indirect: &[],
            refine: Some(&|src, dst, path: &mut Vec<usize>| {
                if src == 1 {
                    assert_eq!(path, &[1]);
                    path.push(dst);
                }
            }),
        },
        |step, path| {
            if let Some(owner) = step.slot_owner {
                if owner == 0 {
                    path.push(step.index);
                } else {
                    assert_eq!(path, &[1, owner]);
                    exits.set(exits.get() | (1 << owner));
                    return Ok::<_, ()>(Exit);
                }
            }
            Ok(Continue)
        },
    )
    .unwrap();
    assert_eq!(exits.get(), (1 << 2) | (1 << 4));
}

#[test]
fn backedges_check_the_entry_and_each_component_needs_an_exit_path() {
    let mut code = vec![
        (
            0,
            P::Bne {
                rs: R::A0,
                rt: R::ZERO,
                target: 0,
            },
        ),
        (4, P::nop()),
        (8, P::Jr { rs: R::RA }),
        (12, P::nop()),
    ];
    let check = |code: &[(u32, P)], leak| {
        FlowGraph::<Psx>::verify_paths(code, 0, Psx::slot, false, |step, saved| {
            *saved |= leak && step.index == 1;
            Ok::<_, &str>(if step.slot_owner == Some(2) {
                Exit
            } else {
                Continue
            })
        })
    };
    check(&code, false).unwrap();
    assert!(matches!(check(&code, true), Err(PathError::Conflict(0))));
    code.extend([(16, P::J { target: 16 }), (20, P::nop())]);
    assert!(matches!(
        check(&code, false),
        Err(PathError::Unreachable(4))
    ));
    code[0].1 = P::Bne {
        rs: R::A0,
        rt: R::ZERO,
        target: 16,
    };
    assert!(matches!(check(&code, false), Err(PathError::NoExit(4))));
    code[4].1 = P::J { target: 80 };
    assert!(matches!(check(&code, false), Err(PathError::Outside(5))));
}

#[test]
fn non_delayed_calls_preserve_the_full_return_point() {
    use v30::{AnalysisPoint, CallTarget, CodeLocation, Instruction as V, InterruptState, V30};
    let at = |off| CodeLocation { seg: 2, off };
    let code = [
        (
            at(0),
            V::Call {
                target: CallTarget::Rel16(60),
            },
        ),
        (at(3), V::Ret { pop: 0 }),
    ];
    let entry = AnalysisPoint::new(at(0), InterruptState::Enabled);
    FlowGraph::<V30>::verify_paths(&code, entry, V30::slot, (), |step, _| {
        assert!(step.slot_owner.is_none());
        if step.index == 0 {
            assert_eq!(step.successors, [1]);
            Ok::<_, &str>(ResumeCall)
        } else {
            assert_eq!(
                *step.point,
                AnalysisPoint::new(at(3), InterruptState::Enabled)
            );
            Ok(Exit)
        }
    })
    .unwrap();
}

#[test]
fn policy_rejection_identifies_the_input_and_propagates_its_reason() {
    use w65c816::{
        AddressingMode as A, AnalysisPoint, CodeLocation, CpuMode, Instruction as I, Mnemonic as M,
        Operand as O, W65C816M8X8 as W,
    };
    let pc = CodeLocation::new(0x80, 0x100);
    let entry = AnalysisPoint::new(pc, CpuMode::NATIVE_M8_X8);
    let code = [(pc, I::new(M::Rtl, A::Implied, O::None))];
    FlowGraph::<W>::verify_paths(&code, entry, W::slot, (), |_, _| Ok::<_, &str>(Exit)).unwrap();
    let result =
        FlowGraph::<W>::verify_paths(&code, entry, W::slot, (), |_, _| Err("unbalanced stack"));
    assert!(matches!(
        result,
        Err(PathError::Rejected(0, "unbalanced stack"))
    ));
}

#[test]
fn an_exit_policy_cannot_approve_a_boundary_or_an_unknown_decode_mode() {
    use w65c816::{
        AddressingMode as A, AnalysisPoint, CodeLocation, CpuMode, Instruction as I, Mnemonic as M,
        Operand as O, W65C816M8X8 as W,
    };
    let pc = |off| CodeLocation::new(0x80, off);
    let entry = AnalysisPoint::new(pc(0), CpuMode::NATIVE_M8_X8);
    let implied = |m| I::new(m, A::Implied, O::None);
    let check = |code: &[(CodeLocation, I)]| {
        FlowGraph::<W>::verify_paths(code, entry, W::slot, (), |step, _| {
            Ok::<_, &str>(if step.successors.is_empty() {
                Exit
            } else {
                Continue
            })
        })
    };
    check(&[(pc(0), implied(M::Nop)), (pc(1), implied(M::Rts))]).unwrap();
    for op in [M::Rti, M::Wai, M::Stp] {
        assert!(matches!(
            check(&[(pc(0), implied(op))]),
            Err(PathError::Unsupported(0))
        ));
    }
    assert!(matches!(
        check(&[(pc(0), implied(M::Plp)), (pc(1), implied(M::Rts))]),
        Err(PathError::Flow(FlowError::Semantics(_)))
    ));
}

#[test]
fn a_branch_slot_load_must_be_ready_on_both_paths() {
    use program_analysis::{ReadyError, verify_ready_paths};
    use psx_r3000a::Location::Gpr;
    let load = P::Lw {
        rt: R::T0,
        base: R::A0,
        offset: 0,
    };
    let read = P::Addu {
        rd: R::V0,
        rs: R::T0,
        rt: R::ZERO,
    };
    let overwrite = P::Addiu {
        rt: R::T0,
        rs: R::ZERO,
        immediate: 0,
    };
    let base = [
        (
            0,
            P::Bne {
                rs: R::A0,
                rt: R::ZERO,
                target: 20,
            },
        ),
        (4, load),
        (8, P::nop()),
        (12, P::Jr { rs: R::RA }),
        (16, read.clone()),
        (20, P::nop()),
        (24, P::Jr { rs: R::RA }),
        (28, read.clone()),
    ];
    let check = |code: &[(u32, P)]| {
        verify_ready_paths::<Psx, _, _>(code, 0, (), |step, _| {
            Ok::<_, &str>(if matches!(step.slot_owner, Some(3 | 6)) {
                Exit
            } else {
                Continue
            })
        })
    };
    check(&base).unwrap();
    for i in [2, 5] {
        for replacement in [read.clone(), overwrite.clone()] {
            let mut bad = base.clone();
            bad[i].1 = replacement;
            assert!(matches!(check(&bad),
                Err(PathError::Rejected(at, ReadyError::PendingAccess(Gpr(R::T0)))) if at == i
            ));
        }
    }
}

#[test]
fn a_load_may_not_escape_through_a_call_or_return_slot() {
    use program_analysis::{ReadyError, verify_ready_paths};
    use psx_r3000a::Location::Gpr;
    let base = [
        (0, P::Jal { target: 40 }),
        (4, P::nop()),
        (8, P::Jr { rs: R::RA }),
        (12, P::nop()),
    ];
    for slot in [1, 3] {
        let mut code = base.clone();
        code[slot].1 = P::Lw {
            rt: R::T0,
            base: R::A0,
            offset: 0,
        };
        let result = verify_ready_paths::<Psx, _, _>(&code, 0, (), |step, _| {
            Ok::<_, &str>(match step.slot_owner {
                Some(0) => ResumeCall,
                Some(2) => Exit,
                _ => Continue,
            })
        });
        assert!(
            matches!(result, Err(PathError::Rejected(at, ReadyError::PendingBoundary(Gpr(R::T0)))) if at==slot)
        );
    }
}

#[test]
fn one_external_branch_arm_or_an_unencodable_word_invalidates_the_routine() {
    let check = |code: &[(u32, P)]| {
        FlowGraph::<Psx>::verify_paths(code, 0, Psx::slot, (), |step, _| {
            Ok::<_, &str>(if step.slot_owner == Some(2) {
                Exit
            } else {
                Continue
            })
        })
    };
    let mut code = [
        (
            0,
            P::Bne {
                rs: R::A0,
                rt: R::ZERO,
                target: 0x40,
            },
        ),
        (4, P::nop()),
        (8, P::Jr { rs: R::RA }),
        (12, P::nop()),
    ];
    assert!(matches!(check(&code), Err(PathError::Outside(1))));
    code[0].1 = P::Sll {
        rd: R::T0,
        rt: R::T1,
        shift: 32,
    };
    assert!(matches!(check(&code), Err(PathError::Encoding(0))));
}

#[test]
fn a_rejected_delay_slot_uses_its_input_index_and_the_actual_failure_kind() {
    use program_analysis::{AnalysisError, RegisterAnalysis};
    use typed_isa_core::SequenceError;

    let invalid = P::Sll {
        rd: R::T0,
        rt: R::T1,
        shift: 32,
    };
    let mut code = [(4, invalid.clone()), (0, P::Jr { rs: R::RA })];
    let check = |c: &[(u32, P)]| {
        FlowGraph::<Psx>::verify_paths(c, 0, Psx::slot, (), |_, _| Ok::<_, ()>(Continue))
    };
    assert!(matches!(
        RegisterAnalysis::<Psx>::analyze(&code, 0, &[]),
        Err(AnalysisError::Encoding(0))
    ));
    assert!(matches!(check(&code), Err(PathError::Encoding(0))));

    // JALR with the same source and link has bytes but no defined execution.
    code[0].1 = P::nop();
    code[1].1 = P::Jalr {
        rs: R::RA,
        rd: R::RA,
    };
    assert!(matches!(
        check(&code),
        Err(PathError::Flow(FlowError::Semantics(
            SequenceError::Semantics {
                index: 1,
                source: psx_r3000a::SemanticError::AliasedLink { .. }
            }
        )))
    ));
    // An unrelated malformed input must not preempt reachability diagnostics.
    code[1].1 = P::Jr { rs: R::RA };
    let [slot, jump] = code;
    let dead = [slot, jump, (8, invalid)];
    assert!(matches!(check(&dead), Err(PathError::Unreachable(2))));
}

#[test]
fn an_arrival_with_a_pending_write_cannot_merge_with_a_settled_one() {
    use program_analysis::verify_ready_paths;
    let code = [
        (
            0,
            P::Bne {
                rs: R::A0,
                rt: R::ZERO,
                target: 12,
            },
        ),
        (4, P::nop()),
        (
            8,
            P::Lw {
                rt: R::T0,
                base: R::A0,
                offset: 0,
            },
        ),
        (12, P::Jr { rs: R::RA }),
        (16, P::nop()),
    ];
    let result = verify_ready_paths::<Psx, _, _>(&code, 0, (), |step, _| {
        Ok::<_, &str>(if step.slot_owner == Some(3) {
            Exit
        } else {
            Continue
        })
    });
    assert!(matches!(result, Err(PathError::Conflict(3))));
}
