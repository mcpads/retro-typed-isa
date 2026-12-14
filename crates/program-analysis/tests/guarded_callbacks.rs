use program_analysis::{
    RegisterValue,
    calls::{
        Callback, Contract, Function, Origin, Permit, WordContract, WordProof, verify_psx,
        verify_psx_with_words, verify_sh2_with_words,
    },
};
use psx_r3000a::{
    Instruction as I,
    Location::{self as L, Gpr},
    Register as R,
};
use sh2::{Instruction as H, Location as M, Register as G};
use typed_isa_core::{FlowGraph, IndirectCall, PathAction, PathPolicy};

const POINTER: u32 = 0x400;
const OTHER: u32 = 0x404;
const SITE: u32 = 36;
const INPUT: L = Gpr(R::A0);

fn add(rt: R, rs: R, immediate: i16) -> I {
    I::Addiu { rt, rs, immediate }
}
fn read(rt: R, word: u32) -> I {
    I::Lw {
        rt,
        base: R::ZERO,
        offset: word as i16,
    }
}
fn branch(rs: R, target: u32) -> I {
    I::Beq {
        rs,
        rt: R::ZERO,
        target,
    }
}
fn psx() -> Vec<(u32, I)> {
    [
        add(R::SP, R::SP, -16),
        I::Sw {
            rt: R::RA,
            base: R::SP,
            offset: 12,
        },
        I::nop(),
        I::nop(),
        read(R::T0, POINTER),
        I::nop(),
        branch(R::T0, 44),
        I::nop(),
        I::nop(),
        I::Jalr {
            rs: R::T0,
            rd: R::RA,
        },
        add(R::A0, R::ZERO, 7),
        I::Lw {
            rt: R::RA,
            base: R::SP,
            offset: 12,
        },
        add(R::SP, R::SP, 16),
        I::Jr { rs: R::RA },
        I::nop(),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, op)| (4 * i as u32, op))
    .collect()
}

fn psx_check(
    body: &[(u32, I)],
    word: u32,
) -> Result<WordProof<L>, program_analysis::calls::Error<psx_r3000a::SemanticError, L>> {
    let cb = Callback {
        site: SITE,
        word,
        contract: Contract {
            requires: &[(INPUT, 7..=7)],
            stack_arguments: 8,
            ..Default::default()
        },
        preserves: &[OTHER],
    };
    let root = [
        (0x100, add(R::SP, R::SP, -8)),
        (
            0x104,
            I::Sw {
                rt: R::RA,
                base: R::SP,
                offset: 4,
            },
        ),
        (0x108, I::Jal { target: 0 }),
        (0x10c, I::nop()),
        (
            0x110,
            I::Lw {
                rt: R::RA,
                base: R::SP,
                offset: 4,
            },
        ),
        (0x114, add(R::SP, R::SP, 8)),
        (0x118, I::Jr { rs: R::RA }),
        (0x11c, I::nop()),
    ];
    let detour = [
        (0x200, add(R::T1, R::ZERO, 0x380)),
        (0x204, I::Jr { rs: R::T1 }),
        (0x208, I::nop()),
    ];
    verify_psx_with_words(
        &[
            Function::new(0x200, &detour, Contract::default()).with_exit_jumps(&[(0x204, 0x380)]),
            Function::new(0x100, &root, Contract::default()),
            Function::new(0, body, Contract::default())
                .with_callbacks(&[cb])
                .with_words(WordContract {
                    preserves: &[OTHER],
                    ..Default::default()
                }),
        ],
        8,
        &[],
        &[POINTER, OTHER],
        |_| Permit::Word(POINTER),
    )
}

#[test]
fn guarded_calls_do_not_become_concrete_edges_or_total_stack_bounds() {
    let body = psx();
    let proof = psx_check(&body, POINTER).unwrap();
    let graph = &proof.graph;
    assert_eq!(graph.calls(0).unwrap(), &[]);
    let cb = graph.callbacks(0).unwrap();
    assert_eq!(cb.len(), 1);
    assert_eq!((cb[0].site, cb[0].word, cb[0].depth), (SITE, POINTER, 16));
    assert_eq!(
        graph.reachable(0x100).unwrap().collect::<Vec<_>>(),
        [0, 0x100]
    );
    assert_eq!(graph.assumptions().count(), 0);
    assert_eq!(graph.stack(0x100).unwrap().checked(), 24);
    assert_eq!(graph.stack(0x100).unwrap().bound(), None);
    assert_eq!(
        proof.inputs(SITE).unwrap().origin(&INPUT),
        Some(Origin::Constant(7))
    );
    assert!(
        verify_psx(&[Function::new(0, &body, Contract::default())], 8, |_| {
            false
        })
        .is_err()
    );
    assert!(psx_check(&body, OTHER).is_err());
}

#[test]
fn every_path_must_use_the_same_ready_word_and_nonzero_arm() {
    let mut body = psx();
    for (i, op) in [
        (2, branch(R::A0, SITE)),
        (2, branch(R::A0, 32)),
        (2, branch(R::A0, 24)),
        (4, read(R::T0, OTHER)),
        (4, read(R::T1, POINTER)),
        (4, add(R::T0, R::ZERO, 0)),
        (5, add(R::T1, R::T0, 0)),
        (6, branch(R::T0, SITE)),
        (6, branch(R::T0, 32)),
        (6, branch(R::T1, 44)),
        (
            6,
            I::Bne {
                rs: R::T0,
                rt: R::ZERO,
                target: 44,
            },
        ),
        (7, add(R::T0, R::ZERO, 1)),
        (7, read(R::T0, POINTER)),
        (8, add(R::T0, R::T1, 0)),
        (
            8,
            I::Sw {
                rt: R::ZERO,
                base: R::ZERO,
                offset: POINTER as i16,
            },
        ),
        (
            9,
            I::Jalr {
                rs: R::T1,
                rd: R::RA,
            },
        ),
        (10, add(R::A0, R::ZERO, 6)),
        (10, read(R::A1, OTHER)),
    ] {
        let original = std::mem::replace(&mut body[i].1, op);
        assert!(
            psx_check(&body, POINTER).is_err(),
            "accepted {i} {:?}",
            body[i].1
        );
        body[i].1 = original;
    }
    // Link formation samples the already guarded source before the slot.
    body[8].1 = add(R::A0, R::ZERO, 7);
    body[10].1 = add(R::T0, R::ZERO, 0);
    assert!(psx_check(&body, POINTER).is_ok());
}

#[test]
fn an_external_guard_cannot_turn_local_code_or_data_into_an_interface() {
    let mut body = psx();
    body[3].1 = I::Sw {
        rt: R::T1,
        base: R::ZERO,
        offset: POINTER as i16,
    };
    for (address, valid) in [
        (4, false),
        (44, false),
        (0x302, false),
        (0x200, false),
        (OTHER, false),
        (0x300, true),
    ] {
        body[2].1 = add(R::T1, R::ZERO, address as i16);
        assert_eq!(
            psx_check(&body, POINTER).is_ok(),
            valid,
            "address {address:#x}"
        );
    }
}

#[test]
fn an_interface_does_not_authorize_a_direct_call_a_jump_or_a_second_policy() {
    use psx_r3000a::PsxR3000A as Cpu;
    let code = psx();
    let run = |body: &[(u32, I)], spec: &[(usize, IndirectCall<u32>)]| {
        FlowGraph::<Cpu>::verify_paths_with_policy(
            body,
            0,
            |op, _| !op.has_delay_slot(),
            (),
            |_, _| None,
            PathPolicy {
                indirect: spec,
                refine: None,
            },
            |step, _| {
                Ok::<_, ()>(match step.slot_owner {
                    Some(9) => PathAction::ResumeCall,
                    Some(13) => PathAction::Exit,
                    _ => PathAction::Continue,
                })
            },
        )
    };
    let open = (9, IndirectCall::External);
    assert!(run(&code, &[open]).is_ok());
    for spec in [
        &[][..],
        &[open, open],
        &[open, (9, IndirectCall::Target(0x100))],
        &[(13, IndirectCall::External), open],
        &[open, (6, IndirectCall::External)],
        &[(9, IndirectCall::Target(44))],
    ] {
        assert!(run(&code, spec).is_err());
    }
    let mut direct = code.clone();
    direct[9].1 = I::Jal { target: 0x100 };
    assert!(run(&direct, &[open]).is_err());
    direct[9].1 = I::Jr { rs: R::T0 };
    assert!(run(&direct, &[open]).is_err());
}

#[test]
fn sh2_uses_the_tested_register_and_an_undisturbed_t_flag() {
    let pointer = 0x60;
    let reg = M::Register(G::R2);
    let ops = [
        H::StsLPr { rn: G::R15 },
        H::MovImm {
            rn: G::R1,
            imm: pointer as i8,
        },
        H::MovLLoad {
            rm: G::R1,
            rn: G::R2,
        },
        H::Tst {
            rm: G::R2,
            rn: G::R2,
        },
        H::Bts { disp: 2 },
        H::Nop,
        H::Jsr { rm: G::R2 },
        H::MovImm { rn: G::R2, imm: 7 },
        H::LdsLPr { rm: G::R15 },
        H::Rts,
        H::Nop,
    ];
    let mut body: Vec<_> = ops
        .into_iter()
        .enumerate()
        .map(|(i, op)| (i as u32 * 2, op))
        .collect();
    let run = |ops: &[(u32, H)], pool: &[(u32, [u8; 4])]| {
        let requires = [(reg, 7..=7)];
        let cb = Callback {
            site: 12,
            word: pointer,
            contract: Contract {
                requires: &requires,
                ..Default::default()
            },
            preserves: &[],
        };
        verify_sh2_with_words(
            &[Function::new(0, ops, Contract::default()).with_callbacks(&[cb])],
            4,
            pool,
            &[pointer],
            |_| Permit::Reject,
        )
    };
    let p = run(&body, &[]).unwrap();
    assert_eq!(
        p.inputs(12).unwrap().registers().get(&reg),
        RegisterValue::Constant(7)
    );
    assert_eq!(p.graph.stack(0).unwrap().bound(), None);
    assert!(run(&body, &[(pointer, 0u32.to_be_bytes())]).is_err());
    for (i, op) in [
        (3, H::Nop),
        (
            3,
            H::Tst {
                rm: G::R1,
                rn: G::R2,
            },
        ),
        (4, H::Bfs { disp: 2 }),
        (4, H::Bts { disp: 0 }),
        (5, H::MovImm { rn: G::R2, imm: 1 }),
        (6, H::Jsr { rm: G::R1 }),
    ] {
        let old = std::mem::replace(&mut body[i].1, op);
        assert!(run(&body, &[]).is_err());
        body[i].1 = old;
    }
    body[4].1 = H::Bt { disp: 2 };
    assert!(run(&body, &[]).is_ok());
}
