//! Independent, placed examples for the SH-4 register and call policies.
use program_analysis::{RegisterAnalysis, RegisterValue::Constant, calls::*};
use sh4::{
    AnalysisPoint, FloatBank, FloatLaneBank, FloatRegister, FpscrState, FpuPrecision,
    FpuTransferSize, GeneralRegisterBank, GeneralRegisterLocation as G, Instruction as I,
    Location as L, Register as R, Sh4Pr0Sz0,
};
const MODE: FpscrState = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);
const fn reg(r: R) -> L {
    L::General(G::Primary(r))
}
const FR15: L = L::FloatLane {
    bank: FloatLaneBank::Primary,
    index: 15,
};

// Deliberately discontinuous code. The first JMP reuses its source in the
// slot. Both a correct slot and the MOV.L at its own aligned PC are essential.
fn body() -> Vec<(u32, I)> {
    let f = FloatRegister::new(15).unwrap();
    vec![
        (
            0x1000,
            I::MovLPcRel {
                disp: 15,
                rn: R::R0,
            },
        ),
        (0x1002, I::Jmp { rm: R::R0 }),
        (0x1004, I::MovImm { imm: 0, rn: R::R0 }),
        (
            0x1100,
            I::MovLStorePreDec {
                rm: R::R14,
                rn: R::R15,
            },
        ),
        (0x1102, I::FmovStorePreDec { frm: f, rn: R::R15 }),
        (0x1104, I::StsLPr { rn: R::R15 }),
        (
            0x1106,
            I::MovLPcRel {
                disp: 14,
                rn: R::R4,
            },
        ),
        (
            0x1108,
            I::MovLPcRel {
                disp: 14,
                rn: R::R0,
            },
        ),
        (0x110a, I::Jsr { rm: R::R0 }),
        (0x110c, I::MovImm { imm: 2, rn: R::R5 }),
        (0x110e, I::LdsLPr { rm: R::R15 }),
        (0x1110, I::FmovLoadPostInc { rm: R::R15, frn: f }),
        (
            0x1112,
            I::MovLPcRel {
                disp: 13,
                rn: R::R0,
            },
        ),
        (0x1114, I::Jmp { rm: R::R0 }),
        (
            0x1116,
            I::MovLLoadPostInc {
                rm: R::R15,
                rn: R::R14,
            },
        ),
    ]
}
const POOL: [(u32, [u8; 4]); 4] = [
    (0x1040, 0x1100u32.to_le_bytes()),
    (0x1140, 0x2060u32.to_le_bytes()),
    (0x1144, 0x3080u32.to_le_bytes()),
    (0x1148, 0x1006u32.to_le_bytes()),
];

fn check(
    code: &[(u32, I)],
    pool: &[(u32, [u8; 4])],
    local: &[(u32, u32)],
    exits: &[(u32, u32)],
) -> Result<Proof, Error<sh4::SemanticError, L>> {
    let args = [(reg(R::R4), 0x2060..=0x2060), (reg(R::R5), 2..=2)];
    let saves = [reg(R::R14), FR15, L::Pr];
    verify_sh4_with_literals(
        &[
            Function::new(
                0x1000,
                code,
                Contract {
                    preserves: &saves,
                    ..Default::default()
                },
            )
            .with_local_jumps(local)
            .with_exit_jumps(exits)
            .with_indirect_calls(&[(0x110a, 0x3080)]),
            Function::external(
                0x3080,
                Contract {
                    requires: &args,
                    ..Default::default()
                },
            ),
        ],
        MODE,
        4,
        pool,
        |_| false,
    )
}

const LOCAL: &[(u32, u32)] = &[(0x1002, 0x1100)];
const EXITS: &[(u32, u32)] = &[(0x1114, 0x1006)];

#[test]
fn transfer_sites_follow_their_own_body_in_original_input_order() {
    // Descriptions name PCs. Reversing the inventory also separates every
    // owner from the slot that follows it in execution order.
    let mut code = body();
    code.reverse();
    let proof = check(&code, &POOL, LOCAL, EXITS).unwrap();
    assert_eq!(
        proof.calls(0x1000).unwrap(),
        &[Call {
            site: 0x110a,
            target: 0x3080,
            depth: 12,
        }]
    );
    assert!(matches!(
        check(&code, &POOL, LOCAL, &[(0x1002, 0x1006)]),
        Err(Error::Inventory(0x1002))
    ));

    let first = [(0x1000, I::Rts), (0x1002, I::Nop)];
    let second = [(0x2000, I::Jmp { rm: R::R0 }), (0x2002, I::Nop)];
    let root = || Function::new(0x1000, &first, Contract::default());
    for bad in [
        root().with_indirect_calls(&[(0x2000, 0x3000)]),
        root().with_local_jumps(&[(0x2000, 0x1000)]),
        root().with_exit_jumps(&[(0x2000, 0x3000)]),
    ] {
        let other = Function::new(0x2000, &second, Contract::default());
        assert!(matches!(
            verify_sh4_with_literals(&[bad, other], MODE, 4, &[], |_| false),
            Err(Error::Inventory(0x2000))
        ));
    }
}

#[test]
fn follow_local_jumps_and_prove_the_call_and_exit_at_their_owners() {
    let code = body();
    let proof = check(&code, &POOL, LOCAL, EXITS).unwrap();
    assert_eq!(proof.stack(0x1000).unwrap().local(), 12);
    assert_eq!(proof.stack(0x1000).unwrap().bound(), None);
    assert_eq!(
        proof.calls(0x1000).unwrap(),
        &[Call {
            site: 0x110a,
            target: 0x3080,
            depth: 12
        }]
    );
    for i in 0..POOL.len() {
        let mut wrong = POOL;
        wrong[i].1[0] += 2;
        let msg = check(&code, &wrong, LOCAL, EXITS).unwrap_err().to_string();
        let error = ["jump", "input", "callee", "jump"][i];
        assert!(msg.contains(error), "{i}: {msg}");
        wrong[i].1 = POOL[i].1;
        wrong[i].1.reverse();
        assert!(check(&code, &wrong, LOCAL, EXITS).is_err());
    }
    assert!(check(&code, &POOL[1..], LOCAL, EXITS).is_err());
    for (pc, op) in [
        (0x110c, I::MovImm { imm: 1, rn: R::R5 }),
        (0x110c, I::LdsPr { rm: R::R0 }),
        (
            0x1110,
            I::FmovLoadPostInc {
                rm: R::R15,
                frn: FloatRegister::new(14).unwrap(),
            },
        ),
        (0x1116, I::Nop),
        (0x1004, I::Frchg),
        (0x1004, I::MovLPcRel { disp: 0, rn: R::R0 }),
        (0x1004, I::LdcSr { rm: R::R2 }),
    ] {
        let mut bad = body();
        bad.iter_mut().find(|(a, _)| *a == pc).unwrap().1 = op;
        assert!(check(&bad, &POOL, LOCAL, EXITS).is_err(), "{op:?}");
    }
}

#[test]
fn local_jumps_and_external_exits_are_disjoint_obligations() {
    let code = body();
    for local in [
        &[][..],
        &[(0x1002, 0x1006)],
        &[(0x1002, 0x1100), (0x1002, 0x1100)],
        &[(0x110a, 0x1100)],
        &[(0x1004, 0x1100)],
    ] {
        assert!(check(&code, &POOL, local, EXITS).is_err());
    }
    for exits in [
        &[][..],
        &[(0x1114, 0x1100)],
        &[(0x1114, 0x1140)],
        &[(0x1114, 0x1007)],
        &[(0x1002, 0x1006)],
    ] {
        assert!(check(&code, &POOL, LOCAL, exits).is_err());
    }
    let detour = [
        (0, I::MovImm { imm: 64, rn: R::R0 }),
        (2, I::Jmp { rm: R::R0 }),
        (4, I::Nop),
    ];
    let caller = [
        (8, I::StsLPr { rn: R::R15 }),
        (10, I::Bsr { disp: -7 }),
        (12, I::Nop),
        (14, I::LdsLPr { rm: R::R15 }),
        (16, I::Rts),
        (18, I::Nop),
    ];
    let result = verify_sh4_with_literals(
        &[
            Function::new(0, &detour, Contract::default()).with_exit_jumps(&[(2, 64)]),
            Function::new(8, &caller, Contract::default()),
        ],
        MODE,
        4,
        &[],
        |_| false,
    );
    assert!(result.unwrap_err().to_string().contains("callee"));
}

#[test]
fn integer_operands_use_the_selected_physical_bank_and_wrapping_pc() {
    let code = [
        (0, I::MovImm { imm: 6, rn: R::R1 }),
        (
            2,
            I::MovReg {
                rm: R::R1,
                rn: R::R8,
            },
        ),
        (4, I::Shll2 { rn: R::R8 }),
        (6, I::Nop),
    ];
    let before = |bank| {
        RegisterAnalysis::<Sh4Pr0Sz0>::analyze(
            &code,
            AnalysisPoint::for_profile::<Sh4Pr0Sz0>(0, bank, FloatBank::Primary),
            &[reg(R::R1), reg(R::R8)],
        )
        .unwrap()
        .before(3, &reg(R::R8))
        .unwrap()
        .constant
    };
    assert_eq!(before(GeneralRegisterBank::Primary), Some(24));
    assert_eq!(before(GeneralRegisterBank::Banked), None);
    assert_eq!(before(GeneralRegisterBank::Unknown), None);
    assert_eq!(
        I::Mova { disp: 1 }.literal_pool_address(0xffff_fffe),
        Some(4)
    );
    assert_eq!(
        I::MovWPcRel { disp: 0, rn: R::R1 }.literal_pool_address(0xffff_fffe),
        Some(2)
    );
}

#[test]
fn sign_extend_only_the_referenced_little_endian_half_of_a_declared_word() {
    let code = [
        (0, I::MovWPcRel { disp: 3, rn: R::R1 }),
        (2, I::Rts),
        (4, I::Nop),
    ];
    let returns = [(reg(R::R1), Constant(0xffff_8001))];
    let def = Function::new(
        0,
        &code,
        Contract {
            returns: &returns,
            ..Default::default()
        },
    );
    for precision in [FpuPrecision::Single, FpuPrecision::Double] {
        for size in [FpuTransferSize::Single, FpuTransferSize::Pair] {
            verify_sh4_with_literals(
                std::slice::from_ref(&def),
                FpscrState::new(precision, size),
                4,
                &[(8, [0, 1, 1, 0x80])],
                |_| false,
            )
            .unwrap();
        }
    }
}

// Renesas SH-4 software manual §9.59. MOV.L uses base + 4*d.
// https://www.renesas.com/en/document/mas/sh-4-software-manual#page=364
#[test]
fn primary_sh4_profiles_use_the_same_integer_stack_coordinates() {
    use sh4::{FpuPrecision as P, FpuTransferSize as T};
    for pr in [P::Single, P::Double] {
        for sz in [T::Single, T::Pair] {
            let mode = FpscrState::new(pr, sz);
            let run = |op| {
                let code: Vec<_> = [0x2fe6, 0x6ef3, op, 0x6ef6, 0x000b, 0x0009]
                    .into_iter()
                    .enumerate()
                    .map(|(i, w)| (0x1000 + 2 * i as u32, sh4::decode_word(w, mode).unwrap()))
                    .collect();
                let keep = [reg(R::R14)];
                let body = Function::new(
                    0x1000,
                    &code,
                    Contract {
                        stack_arguments: 4,
                        preserves: &keep,
                        ..Default::default()
                    },
                );
                verify_sh4_with_literals(&[body], mode, 4, &[], |_| false)
            };
            for op in [0x50e0, 0x50f1, 0x50e1, 0x1f01] {
                run(op).unwrap();
            }
            for op in [0x50e2, 0x1e02, 0x5fe1] {
                assert!(run(op).is_err());
            }
        }
    }
}
