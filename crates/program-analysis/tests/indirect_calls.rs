use program_analysis::{RegisterValue::*, calls::*};
use psx_r3000a::{Instruction as P, Location::Gpr, Register as M};
use sh2::{
    Instruction as I,
    Location::{self as L, Register as G},
    Register as R,
};
use typed_isa_core::{FlowGraph, PathAction, PathError};

fn code(ops: &[I]) -> Vec<(u32, I)> {
    ops.iter()
        .enumerate()
        .map(|(i, &op)| (2 * i as u32, op))
        .collect()
}

const TARGET: u32 = 0x1200;
const LINK: I = I::StsLPr { rn: R::R15 };
const RESTORE: I = I::LdsLPr { rm: R::R15 };
const RETURN: P = P::Jr { rs: M::RA };

#[test]
fn a_literal_can_prove_the_target_before_the_slot_reuses_its_register() {
    let addr = 0x40;
    let bytes = TARGET.to_be_bytes();
    let caller = code(&[
        LINK,
        I::MovLPcRel {
            rn: R::R1,
            disp: 15,
        },
        I::MovReg {
            rm: R::R1,
            rn: R::R2,
        },
        I::Jsr { rm: R::R2 },
        I::MovImm { rn: R::R2, imm: 7 },
        RESTORE,
        I::Rts,
        I::Nop,
    ]);
    let callee = [
        (TARGET, I::Rts),
        (
            TARGET + 2,
            I::MovReg {
                rm: R::R2,
                rn: R::R0,
            },
        ),
    ];
    let check = |sites: &[(u32, u32)], literals: &[(u32, [u8; 4])]| {
        let output = &[(G(R::R0), Constant(7))];
        verify_sh2_with_literals(
            &[
                Function::new(
                    0,
                    &caller,
                    Contract {
                        returns: output,
                        ..Default::default()
                    },
                )
                .with_indirect_calls(sites),
                Function::new(
                    TARGET,
                    &callee,
                    Contract {
                        requires: &[(G(R::R2), 7..=7)],
                        returns: output,
                        ..Default::default()
                    },
                ),
            ],
            4,
            literals,
            |_| false,
        )
    };
    let site = &[(6, TARGET)];
    let literal = &[(addr, bytes)];
    let proof = check(site, literal).unwrap();
    assert_eq!(
        proof.calls(0).unwrap(),
        [Call {
            site: 6,
            target: TARGET,
            depth: 4
        }]
    );
    assert_eq!(proof.stack(0).unwrap().bound(), Some(4));
    assert!(check(&[], literal).is_err());
    for sites in [
        [(6, TARGET), (6, TARGET)],
        [(6, TARGET), (0, TARGET)],
        [(8, TARGET), (6, TARGET)],
    ] {
        assert!(check(&sites, literal).is_err());
    }
    for other in [0, 2, 0x1220] {
        assert!(check(&[(6, other)], literal).is_err());
    }
    for words in [
        vec![],
        vec![(addr + 4, bytes)],
        vec![(addr, TARGET.to_le_bytes())],
        vec![(addr, bytes), (addr, bytes)],
        vec![(addr, bytes), (0, bytes)],
        vec![(addr, bytes), (TARGET, bytes)],
        vec![(addr, bytes), (addr + 2, bytes)],
    ] {
        assert!(check(site, &words).is_err());
    }
    // No graph used for ordinary liveness may acquire the return edge.
    let graph = FlowGraph::<sh2::Sh2>::propagate_with_slots(&caller, 0, |_, _| true).unwrap();
    assert_eq!(graph.input_index(4), Some(4));
    assert_eq!(graph.input_index(5), None);
    assert!(
        FlowGraph::<sh2::Sh2>::verify_paths(
            &caller,
            0,
            |_, _| true,
            (),
            |_, _| { Ok::<_, ()>(PathAction::Continue) }
        )
        .is_err()
    );
}

#[test]
fn the_slot_cannot_supply_a_missing_target_or_overwrite_the_link() {
    let mut caller = code(&[
        LINK,
        I::MovImm { rn: R::R1, imm: 64 },
        I::Jsr { rm: R::R1 },
        I::Nop,
        RESTORE,
        I::Rts,
        I::Nop,
    ]);
    let check = |code: &[(u32, I)]| {
        verify_sh2(
            &[
                Function::new(0, code, Contract::default()).with_indirect_calls(&[(4, 64)]),
                Function::external(64, Contract::default()),
            ],
            4,
            |_| false,
        )
    };
    check(&caller).unwrap();
    caller[3].1 = I::LdsPr { rm: R::R2 };
    assert!(check(&caller).is_err());
    caller[3].1 = caller[1].1;
    caller[1].1 = I::Nop;
    assert!(check(&caller).is_err());
    caller[1].1 = I::MovImm { rn: R::R1, imm: 68 };
    assert!(check(&caller).is_err());
}

#[test]
fn only_private_longwords_and_a_proved_frame_pointer_can_restore_the_caller() {
    let mut outer = code(&[
        I::MovLStorePreDec {
            rm: R::R14,
            rn: R::R15,
        },
        LINK,
        I::AddImm {
            rn: R::R15,
            imm: -4,
        },
        I::MovReg {
            rm: R::R15,
            rn: R::R14,
        },
        I::MovLStore {
            rm: R::R0,
            rn: R::R14,
        },
        I::Bsr { disp: 25 },
        I::Nop,
        I::MovLLoad {
            rm: R::R14,
            rn: R::R0,
        },
        I::AddImm { rn: R::R14, imm: 4 },
        I::MovReg {
            rm: R::R14,
            rn: R::R15,
        },
        RESTORE,
        I::Rts,
        I::MovLLoadPostInc {
            rm: R::R15,
            rn: R::R14,
        },
    ]);
    let mut inner = [
        (64, I::StcLSr { rn: R::R15 }),
        (66, I::CmpEqImm { imm: 3 }),
        (68, I::MovImm { rn: R::R0, imm: 0 }),
        (70, I::LdcLSr { rm: R::R15 }),
        (72, I::Rts),
        (74, I::Nop),
    ];
    let check = |caller: &[(u32, I)], callee: &[(u32, I)]| {
        verify_sh2(
            &[
                Function::new(
                    0,
                    caller,
                    Contract {
                        preserves: &[G(R::R14), G(R::R0), L::Sr],
                        ..Default::default()
                    },
                ),
                Function::new(
                    64,
                    callee,
                    Contract {
                        preserves: &[G(R::R14), L::Sr],
                        ..Default::default()
                    },
                ),
            ],
            4,
            |_| false,
        )
    };
    assert_eq!(
        check(&outer, &inner).unwrap().stack(0).unwrap().bound(),
        Some(16)
    );
    for bad in [
        I::Nop,
        I::AddImm { rn: R::R14, imm: 8 },
        I::MovReg {
            rm: R::R0,
            rn: R::R14,
        },
    ] {
        let mut broken = outer.clone();
        broken[8].1 = bad;
        assert!(check(&broken, &inner).is_err());
    }
    inner[0].1 = I::MovLStorePreDec {
        rm: R::R0,
        rn: R::R15,
    };
    assert!(check(&outer, &inner).is_err());
    inner[0].1 = I::StcLSr { rn: R::R15 };
    outer[12].1 = I::MovLLoadPostInc {
        rm: R::R15,
        rn: R::R13,
    };
    assert!(check(&outer, &inner).is_err());
}

#[test]
fn jalr_requires_a_single_proven_target_even_on_a_late_arrival() {
    let load = |n| P::Addiu {
        rt: M::T0,
        rs: M::ZERO,
        immediate: n,
    };
    let mut caller = vec![
        (
            0,
            P::Addu {
                rd: M::S0,
                rs: M::RA,
                rt: M::ZERO,
            },
        ),
        (
            4,
            P::Bne {
                rs: M::A0,
                rt: M::ZERO,
                target: 20,
            },
        ),
        (8, load(64)),
        (12, P::nop()),
        (16, load(64)),
        (
            20,
            P::Jalr {
                rd: M::RA,
                rs: M::T0,
            },
        ),
        (24, load(68)),
        (
            28,
            P::Addu {
                rd: M::RA,
                rs: M::S0,
                rt: M::ZERO,
            },
        ),
        (32, RETURN),
        (36, P::nop()),
    ];
    let check = |code: &[(u32, P)]| {
        verify_psx(
            &[
                Function::new(0, code, Contract::default()).with_indirect_calls(&[(20, 64)]),
                Function::external(
                    64,
                    Contract {
                        preserves: &[Gpr(M::S0)],
                        ..Default::default()
                    },
                ),
            ],
            8,
            |_| false,
        )
    };
    check(&caller).unwrap();
    caller[4].1 = load(68);
    assert!(matches!(
        check(&caller),
        Err(Error::Path {
            source: PathError::Rejected(5, _),
            ..
        })
    ));
    caller[4].1 = load(64);
    caller[5].1 = P::Jalr {
        rd: M::S1,
        rs: M::T0,
    };
    assert!(check(&caller).is_err());
}
