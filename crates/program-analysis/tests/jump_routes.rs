use program_analysis::{
    RegisterAnalysis,
    calls::{Contract, Function, verify_psx, verify_sh2},
};
use psx_r3000a::{Instruction as P, Register as M};
use sh2::{Instruction as H, Register as R, Sh2};
use sm83::{Instruction as G, Register16::Hl, Sm83};
use typed_isa_core::{FlowGraph, PathAction, PathError, PathPolicy, PathRoutes};

#[test]
fn local_routes_use_input_indices_and_cannot_replace_a_return_or_an_exit_check() {
    let code = [
        (9, G::Return),
        (3, G::JumpHl),
        (0, G::Load16Immediate(Hl, 9)),
    ];
    let ordinary = FlowGraph::<Sm83>::propagate(&code, 0).unwrap();
    assert_eq!(ordinary.opaque_exits().collect::<Vec<_>>(), [1]);
    assert_eq!(ordinary.input_index(2), None);
    let check = |local: &[(usize, u16)], fail: bool| {
        FlowGraph::<Sm83>::verify_paths_with_routes(
            &code,
            0,
            |_, _| false,
            None::<u16>,
            |left, right| (left == right).then_some(*left),
            PathRoutes {
                policy: PathPolicy::default(),
                local_jumps: local,
            },
            |step, value| {
                match *step.instruction {
                    G::Load16Immediate(Hl, n) => *value = Some(n),
                    G::JumpHl if fail || *value != Some(9) || step.successors != [0] => {
                        return Err(());
                    }
                    G::Return => return Ok(PathAction::Exit),
                    _ => {}
                }
                Ok(PathAction::Continue)
            },
        )
    };
    check(&[(1, 9)], false).unwrap();
    assert!(matches!(
        check(&[(1, 9)], true),
        Err(PathError::Rejected(1, ()))
    ));
    for routes in [
        vec![],
        vec![(1, 9), (1, 9)],
        vec![(1, 10)],
        vec![(1, 9), (0, 0)],
        vec![(1, 9), (2, 3)],
        vec![(1, 9), (3, 0)],
    ] {
        assert!(check(&routes, false).is_err(), "{routes:?}");
    }
}

#[test]
fn a_declared_loop_without_any_exit_is_still_rejected() {
    let code = [(0, G::Load16Immediate(Hl, 0)), (3, G::JumpHl)];
    let proof = FlowGraph::<Sm83>::verify_paths_with_routes(
        &code,
        0,
        |_, _| false,
        (),
        |_, _| Some(()),
        PathRoutes {
            policy: PathPolicy::default(),
            local_jumps: &[(1, 0)],
        },
        |_, _| Ok::<_, ()>(PathAction::Continue),
    );
    assert!(matches!(proof, Err(PathError::NoExit(_))));
}

#[test]
fn sh2_literal_is_big_endian_and_target_is_sampled_before_the_slot() {
    let code = [
        (10, H::Rts),
        (12, H::Nop),
        (0, H::MovLPcRel { rn: R::R1, disp: 3 }),
        (2, H::Jmp { rm: R::R1 }),
        (4, H::MovImm { rn: R::R1, imm: 4 }),
    ];
    let r1 = sh2::Location::Register(R::R1);
    let f = RegisterAnalysis::<Sh2>::analyze_with_literals(
        &code,
        0,
        &[r1],
        &[(16, 10_u32.to_be_bytes())],
    )
    .unwrap();
    assert_eq!(f.before(1, &r1).unwrap().constant, Some(10));
    assert_eq!(f.after(2, &r1).unwrap().constant, Some(4));
    assert_eq!(f.graph().input_index(3), None);
    let mut body = code;
    body[2].1 = H::MovImm { rn: R::R1, imm: 10 };
    let check =
        |instructions: &[(u32, H)], target| {
            verify_sh2(
                &[Function::new(0, instructions, Contract::default())
                    .with_local_jumps(&[(2, target)])],
                4,
                |_| false,
            )
        };
    check(&body, 10).unwrap();
    assert!(check(&body, 4).is_err());
    body[2].1 = H::MovImm { rn: R::R1, imm: 4 };
    assert!(check(&body, 10).is_err());
}

#[test]
fn psx_non_linking_jumps_carry_slot_writes_and_keep_exit_obligations() {
    let set = |immediate| P::Ori {
        rt: M::T0,
        rs: M::ZERO,
        immediate,
    };
    let jump = P::Jr { rs: M::T0 };
    let mut body = [
        (0, set(16)),
        (4, jump.clone()),
        (8, set(128)),
        (16, jump),
        (20, P::nop()),
    ];
    let check = |code: &[(u32, P)]| {
        verify_psx(
            &[Function::new(0, code, Contract::default())
                .with_local_jumps(&[(4, 16)])
                .with_exit_jumps(&[(16, 128)])],
            4,
            |_| false,
        )
    };
    check(&body).unwrap();
    for op in [
        P::Addiu {
            rt: M::SP,
            rs: M::SP,
            immediate: -4,
        },
        P::Ori {
            rt: M::RA,
            rs: M::ZERO,
            immediate: 8,
        },
        P::Lw {
            rt: M::T1,
            base: M::A0,
            offset: 0,
        },
    ] {
        body[4].1 = op.clone();
        assert!(check(&body).is_err(), "{op:?}");
    }
    body[4].1 = P::nop();
    body[2].1 = set(132);
    assert!(check(&body).is_err());
    body[2].1 = set(128);
    body[3].1 = P::Jr { rs: M::RA };
    assert!(check(&body).is_err());
}
