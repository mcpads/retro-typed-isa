//! U10082E §2.2.9, formats II–IV (§5.1), TRAP (pp. 99–100),
//! Table 6-1 and §6.1. A fatal exception bypasses both save paths.
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
    StaticSemantics,
};
use v810::{
    Condition, ImmediateOperation, Instruction as I, Location as L, PswField as P, Register,
    ShiftOperation, SystemRegister as S, V810,
};

#[test]
fn trap_depends_on_np_and_the_status_to_save_or_output() {
    let (_, facts) = V810::decode_with_semantics(&[0x1f, 0x60], &0x1000).unwrap();
    let effect = |loc, kind| {
        facts
            .location_accesses
            .iter()
            .find(|a| a.location == loc && a.kind == kind)
            .map(|a| a.occurrence)
    };
    for input in [
        L::Psw(P::DuplexedExceptionPending),
        L::SystemRegister(S::Psw),
    ] {
        assert_eq!(effect(input, Read), Some(Always), "{input:?}");
    }
    for saved in [
        L::SystemRegister(S::Ecr),
        L::Psw(P::InterruptDisable),
        L::Psw(P::AddressTrapEnable),
    ] {
        assert_eq!(effect(saved, Write), Some(Conditional), "{saved:?}");
    }
}

#[test]
fn out_of_format_operands_cannot_produce_facts_or_targets() {
    let r = Register::new(3).unwrap();
    for i in [
        I::Trap(32),
        I::JumpRelative(-33_554_434),
        I::JumpAndLink(33_554_432),
        I::Branch {
            condition: Condition::Always,
            displacement: 1,
        },
        I::Branch {
            condition: Condition::Always,
            displacement: 256,
        },
        I::Immediate {
            operation: ImmediateOperation::Add,
            immediate: -17,
            destination: r,
        },
        I::ShiftImmediate {
            operation: ShiftOperation::Left,
            amount: 32,
            destination: r,
        },
        I::LoadSystemRegister {
            source: r,
            destination: S::Ecr,
        },
    ] {
        assert!(V810::semantics(&i, &0x1000).is_err(), "{i:?}");
    }
}

// Table 6-1 distinguishes the saved PC of a duplexed exception from
// that of an ordinary TRAP. NP takes priority over EP (p. 118).
#[test]
fn known_exception_state_selects_one_frame_or_a_machine_fault() {
    use typed_isa_core::{
        ControlAction::Boundary,
        ControlBoundary::{Stop, Trap},
        ControlTarget::Direct,
    };
    for (ep, np, pc_reg, saved_status) in [
        (false, false, S::Eipc, S::Eipsw),
        (true, false, S::Fepc, S::Fepsw),
        (false, true, S::Fepc, S::Fepsw),
        (true, true, S::Fepc, S::Fepsw),
    ] {
        let state = v810::ExceptionState { ep, np };
        for v in 0..32 {
            let facts = V810::semantics_with_exception_state(&I::Trap(v), 0x8000, state).unwrap();
            let kind = v810::Boundary::Trap(v);
            let expected = if np {
                Stop { kind }
            } else if ep {
                Trap {
                    kind,
                    target: Some(Direct(0xffff_ffd0)),
                    resume: Some(0x8000),
                }
            } else {
                Trap {
                    kind,
                    target: Some(Direct(if v < 16 { 0xffff_ffa0 } else { 0xffff_ffb0 })),
                    resume: Some(0x8002),
                }
            };
            assert_eq!(facts.control_flow.action, Boundary(expected));
            for r in [S::Eipc, S::Eipsw, S::Fepc, S::Fepsw, S::Ecr] {
                let saved = !np && [pc_reg, saved_status, S::Ecr].contains(&r);
                assert_eq!(
                    facts
                        .location_accesses
                        .iter()
                        .find(|a| a.location == L::SystemRegister(r) && a.kind == Write)
                        .map(|a| a.occurrence),
                    saved.then_some(Always)
                );
            }
            if np {
                assert!(facts.location_accesses.iter().all(|a| a.kind == Read));
                assert!(facts.static_references.is_empty());
            }
        }
        let reti =
            V810::semantics_with_exception_state(&I::ReturnFromInterrupt, 0x1000, state).unwrap();
        let inputs: Vec<_> = reti
            .location_accesses
            .iter()
            .filter_map(|a| match a.location {
                L::SystemRegister(r) if a.kind == Read => Some((r, a.occurrence)),
                _ => None,
            })
            .collect();
        let (pc, status) = if np {
            (S::Fepc, S::Fepsw)
        } else {
            (S::Eipc, S::Eipsw)
        };
        assert_eq!(inputs, [(pc, Always), (status, Always)]);
    }
}

// §2.2.4. The PSW includes the four interrupt-level bits as a field.
#[test]
fn psw_contains_interrupt_level_separately_from_id() {
    use typed_isa_core::StorageRelation::{Disjoint, Overlapping};
    let level = L::Psw(P::InterruptLevel);
    let id = L::Psw(P::InterruptDisable);
    assert_eq!(
        V810::storage_relation(&level, &L::SystemRegister(S::Psw)),
        Overlapping
    );
    assert_eq!(V810::storage_relation(&level, &id), Disjoint);
}
