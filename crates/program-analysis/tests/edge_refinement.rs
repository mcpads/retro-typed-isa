use program_analysis::{ReadyError, RegisterValue, ValuePathError, verify_value_paths_with_policy};
use psx_r3000a::{Instruction as I, Location::Gpr, PsxR3000A as Cpu, Register as R};
use typed_isa_core::{PathAction, PathError, PathPolicy};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum State {
    Entry,
    Tested,
    Zero,
    Nonzero,
    Done,
}

fn code() -> [(u32, I); 8] {
    // Deliberately out of address order. The branch slot is input 5.
    [
        (
            20,
            I::Addiu {
                rt: R::V0,
                rs: R::ZERO,
                immediate: 2,
            },
        ),
        (24, I::Jr { rs: R::RA }),
        (28, I::nop()),
        (
            0,
            I::Beq {
                rs: R::A0,
                rt: R::ZERO,
                target: 20,
            },
        ),
        (
            8,
            I::Addiu {
                rt: R::V0,
                rs: R::ZERO,
                immediate: 7,
            },
        ),
        (4, I::nop()),
        (
            12,
            I::Beq {
                rs: R::ZERO,
                rt: R::ZERO,
                target: 24,
            },
        ),
        (16, I::nop()),
    ]
}

#[test]
fn both_slot_exits_get_independent_obligations_and_join_register_facts() {
    use State::*;
    let run = |skip_zero: bool| {
        let refine = |src, dst, state: &mut State| {
            if src == 5 {
                assert_eq!(*state, Tested);
                *state = match dst {
                    4 => Nonzero,
                    0 if !skip_zero => Zero,
                    0 => Tested,
                    _ => unreachable!(),
                };
            }
        };
        verify_value_paths_with_policy::<Cpu, _, _>(
            &code(),
            0,
            &[Gpr(R::V0), Gpr(R::A0)],
            &[(Gpr(R::A0), 1)],
            Entry,
            PathPolicy {
                indirect: &[],
                refine: Some(&refine),
            },
            |step, state, before, _| {
                match step.index {
                    3 => {
                        assert_eq!(before.get(&Gpr(R::A0)).constant(), Some(1));
                        *state = Tested;
                    }
                    5 => assert_eq!(*state, Tested),
                    0 if *state != Zero => return Err("skipped zero arm"),
                    4 if *state != Nonzero => return Err("skipped nonzero arm"),
                    0 | 4 => *state = Done,
                    2 => {
                        assert_eq!(*state, Done);
                        return Ok(PathAction::Exit);
                    }
                    1 if before.get(&Gpr(R::V0)) == RegisterValue::Unknown => {
                        // Record the final join by rejecting it deliberately.
                        return Err("different register values");
                    }
                    _ => {}
                }
                Ok(PathAction::Continue)
            },
        )
    };
    for (skip, at, reason) in [
        (false, 1, "different register values"),
        (true, 0, "skipped zero arm"),
    ] {
        assert!(matches!(run(skip), Err(ValuePathError::Path(
            PathError::Rejected(i, ReadyError::Policy(s))
        )) if i == at && s == reason));
    }
}

#[test]
fn an_edge_rule_cannot_clear_a_pending_load_on_either_arm() {
    for i in [0, 4] {
        let mut body = code();
        body[5].1 = I::Lw {
            rt: R::T1,
            base: R::A1,
            offset: 0,
        };
        body[i].1 = I::Addiu {
            rt: R::V0,
            rs: R::T1,
            immediate: 1,
        };
        let result = verify_value_paths_with_policy::<Cpu, _, _>(
            &body,
            0,
            &[],
            &[],
            false,
            PathPolicy {
                indirect: &[],
                refine: Some(&|_, _, slot| *slot = false),
            },
            |step, slot, _, _| {
                *slot = step.slot_owner.is_some();
                Ok::<_, ()>(if step.index == 2 {
                    PathAction::Exit
                } else {
                    PathAction::Continue
                })
            },
        );
        assert!(matches!(result,
            Err(ValuePathError::Path(PathError::Rejected(at, ReadyError::PendingAccess(Gpr(R::T1))))) if at == i));
    }
}
