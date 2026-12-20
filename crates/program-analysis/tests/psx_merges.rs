//! IDT R30xx Software Reference Manual p.113 (load delay) and
//! pp. 253, 255 (merge input bypass). Use program-order edges, including slots.
use program_analysis::{
    AnalysisError,
    Definition::{Entry, Write},
    ReadyError, RegisterAnalysis, verify_ready_paths,
};
use psx_r3000a::{Instruction as I, Location::Gpr, PsxR3000A as Cpu, Register as R};
use typed_isa_core::{
    PathAction::{Continue, Exit},
    PathError,
};

fn left() -> I {
    I::Lwl {
        rt: R::T0,
        base: R::A0,
        offset: 3,
    }
}

fn right() -> I {
    I::Lwr {
        rt: R::T0,
        base: R::A0,
        offset: 0,
    }
}

fn read() -> I {
    I::Addu {
        rd: R::V0,
        rs: R::T0,
        rt: R::ZERO,
    }
}

fn ready(code: &[(u32, I)]) -> Result<(), program_analysis::ReadyPathError<Cpu, ()>> {
    verify_ready_paths::<Cpu, _, _>(code, 0, (), |s, _| {
        Ok(if s.successors.is_empty() {
            Exit
        } else {
            Continue
        })
    })
}

#[test]
fn only_the_merge_input_can_consume_the_first_load_early() {
    let t = Gpr(R::T0);
    for (first, second) in [(left(), right()), (right(), left())] {
        let mut code = [
            (0, first),
            (4, second),
            (8, I::nop()),
            (12, read()),
            (16, I::Jr { rs: R::RA }),
            (20, I::nop()),
        ];
        let a = RegisterAnalysis::<Cpu>::analyze(&code, 0, &[t]).unwrap();
        assert_eq!(a.uses(Entry, &t).unwrap(), [0]);
        assert_eq!(a.uses(Write(0), &t).unwrap(), [1]);
        assert_eq!(a.uses(Write(1), &t).unwrap(), [3]);
        assert_eq!(a.pending(2).collect::<Vec<_>>(), [(1, &t)]);
        assert_eq!(a.before(3, &t).unwrap().definitions, [Write(1)].into());
        ready(&code).unwrap();
        code[2].1 = read();
        assert!(matches!(
            ready(&code),
            Err(PathError::Rejected(2, ReadyError::PendingAccess(l))) if l == t
        ));
    }
}

#[test]
fn a_branch_slot_can_supply_a_merge_at_either_successor() {
    let mut code = [
        (20, right()),
        (
            0,
            I::Bne {
                rs: R::A0,
                rt: R::ZERO,
                target: 20,
            },
        ),
        (4, left()),
        (8, right()),
        (12, I::Jr { rs: R::RA }),
        (16, read()),
        (24, I::Jr { rs: R::RA }),
        (28, read()),
    ];
    ready(&code).unwrap();
    let t = Gpr(R::T0);
    let a = RegisterAnalysis::<Cpu>::analyze(&code, 0, &[t]).unwrap();
    let mut uses: Vec<_> = a
        .uses(Write(1), &t)
        .unwrap()
        .iter()
        .map(|&i| a.graph().input_index(i).unwrap())
        .collect();
    uses.sort();
    assert_eq!(uses, [0, 3]);
    code[0].1 = read();
    assert!(matches!(
        ready(&code),
        Err(PathError::Rejected(0, ReadyError::PendingAccess(l))) if l == t
    ));
}

#[test]
fn the_address_base_is_not_a_forwarded_operand() {
    for second in [
        I::Lwr {
            rt: R::T0,
            base: R::T0,
            offset: 0,
        },
        I::Lw {
            rt: R::T0,
            base: R::A0,
            offset: 0,
        },
        I::Addiu {
            rt: R::T0,
            rs: R::ZERO,
            immediate: 7,
        },
    ] {
        let code = [
            (0, left()),
            (4, second),
            (8, I::Jr { rs: R::RA }),
            (12, I::nop()),
        ];
        assert!(matches!(
            RegisterAnalysis::<Cpu>::analyze(&code, 0, &[]),
            Err(AnalysisError::PendingWrite(1))
        ));
        assert!(matches!(
            ready(&code),
            Err(PathError::Rejected(1, ReadyError::PendingAccess(_)))
        ));
    }
    let code = [
        (0, left()),
        (
            4,
            I::Lwr {
                rt: R::T1,
                base: R::T0,
                offset: 0,
            },
        ),
        (8, I::Jr { rs: R::RA }),
        (12, I::nop()),
    ];
    assert!(matches!(
        ready(&code),
        Err(PathError::Rejected(1, ReadyError::PendingAccess(_)))
    ));
}

#[test]
fn all_arrivals_must_allow_the_bypass_even_when_the_destination_agrees() {
    let mut code = [
        (
            0,
            I::Bne {
                rs: R::A1,
                rt: R::ZERO,
                target: 16,
            },
        ),
        (4, I::nop()),
        (8, I::J { target: 24 }),
        (12, left()),
        (16, I::J { target: 24 }),
        (20, left()),
        (24, right()),
        (28, I::Jr { rs: R::RA }),
        (32, read()),
    ];
    let t = Gpr(R::T0);
    ready(&code).unwrap();
    let a = RegisterAnalysis::<Cpu>::analyze(&code, 0, &[t]).unwrap();
    let merge = (0..code.len())
        .find(|&i| a.graph().input_index(i) == Some(6))
        .unwrap();
    let defs = &a.before(merge, &t).unwrap().definitions;
    assert_eq!(defs.len(), 2);
    for def in defs {
        assert_eq!(a.uses(*def, &t).unwrap(), [merge]);
    }
    for pos in [3, 5] {
        code[pos].1 = I::Lw {
            rt: R::T0,
            base: R::A0,
            offset: 0,
        };
        assert!(matches!(
            ready(&code),
            Err(PathError::Rejected(6, ReadyError::PendingAccess(l))) if l == t
        ));
        assert!(matches!(
            RegisterAnalysis::<Cpu>::analyze(&code, 0, &[t]),
            Err(AnalysisError::PendingWrite(6))
        ));
        code[pos].1 = left();
    }
}

#[test]
fn a_last_merge_still_cannot_escape_a_checked_path() {
    let code = [
        (0, I::J { target: 12 }),
        (4, left()),
        (12, right()),
        (16, I::Jr { rs: R::RA }),
        (20, read()),
    ];
    ready(&code).unwrap();
    // A return slot does not have a following local instruction to settle the load.
    let exit = [(0, left()), (4, I::Jr { rs: R::RA }), (8, right())];
    assert!(matches!(
        ready(&exit),
        Err(PathError::Rejected(2, ReadyError::PendingBoundary(_)))
    ));
    let t = Gpr(R::T0);
    let a = RegisterAnalysis::<Cpu>::analyze(&code[..3], 0, &[t]).unwrap();
    assert_eq!(a.delayed_write(2), Some(&t));
    assert_eq!(a.after(2, &t).unwrap().constant, None);
}
