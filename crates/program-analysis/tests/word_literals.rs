use program_analysis::{
    RegisterValue,
    calls::{
        Contract, Function, Origin, Permit, WordContract, verify_psx_with_words,
        verify_sh2_with_words,
    },
};
use psx_r3000a::{Instruction as I, Location::Gpr, Register as R};
use sh2::{Instruction as H, Location::Register as GprH, Register as S};

const TABLE: u32 = 0x40;
const WRITABLE: u32 = 0x2400;

#[test]
fn stack_inputs_are_snapshots_and_lent_bytes_do_not_survive_a_call() {
    // Save PR, push the caller's R3 then R4. The first BSR slot
    // overwrites R4 without changing the argument already in memory.
    let words = [
        0x4f22, 0x2f36, 0x2f46, 0xb00b, 0xe400, 0xb00b, 0x0009, 0x7f08, 0x4f26, 0x000b, 0x0009,
    ];
    let code: Vec<_> = words
        .into_iter()
        .enumerate()
        .map(|(i, w)| (2 * i as u32, sh2::decode_word(w).unwrap()))
        .collect();
    let a = [(32, H::Rts), (34, H::Nop)];
    let b = [(36, H::Rts), (38, H::Nop)];
    for scratch in [0, 8] {
        let proof = verify_sh2_with_words(
            &[
                Function::new(0, &code, Contract::default()).with_scratch(scratch),
                Function::new(
                    32,
                    &a,
                    Contract {
                        stack_arguments: 4,
                        ..Default::default()
                    },
                ),
                Function::new(
                    36,
                    &b,
                    Contract {
                        stack_arguments: 8,
                        ..Default::default()
                    },
                ),
            ],
            4,
            &[],
            &[],
            |_| Permit::Reject,
        )
        .unwrap();
        let first = proof.inputs(6).unwrap();
        assert_eq!(first.stack_arguments(), 4);
        assert_eq!(first.origin(&GprH(S::R4)), Some(Origin::Constant(0)));
        assert_eq!(
            first.stack_word(0).unwrap().origin,
            Some(Origin::Register(GprH(S::R4)))
        );
        assert_eq!(first.stack_word(4), None);
        assert!(proof.inputs(8).is_none());
        let next = proof.inputs(10).unwrap();
        assert_eq!(next.stack_arguments(), 8);
        let lent = next.stack_word(0).unwrap();
        assert_eq!(lent.value, RegisterValue::Unknown);
        assert_eq!(lent.origin, None);
        assert_eq!(
            next.stack_word(4).unwrap().origin,
            (scratch == 0).then_some(Origin::Register(GprH(S::R3)))
        );
        assert_eq!(next.stack_word(8), None);
    }
}

#[test]
fn a_partial_store_in_the_call_slot_invalidates_exactly_its_word() {
    // SW a1,0(sp), JAL 0x40, SB a0,offset(sp). The saved link is separate.
    let callee = [(0x40, I::Jr { rs: R::RA }), (0x44, I::nop())];
    for offset in [0, 1, 2, 3, 4] {
        let words = [
            0x27bd_fff0,
            0xafbf_000c,
            0xafa5_0000,
            0x0c00_0010,
            0xa3a4_0000 | offset,
            0x8fbf_000c,
            0x27bd_0010,
            0x03e0_0008,
            0,
        ];
        let code: Vec<_> = words
            .into_iter()
            .enumerate()
            .map(|(i, w)| {
                let at = 4 * i as u32;
                (at, psx_r3000a::decode_word(w, at).unwrap())
            })
            .collect();
        let check = |contract| {
            verify_psx_with_words(
                &[
                    Function::new(0, &code, contract),
                    Function::new(
                        0x40,
                        &callee,
                        Contract {
                            stack_arguments: 8,
                            ..Default::default()
                        },
                    ),
                ],
                8,
                &[],
                &[],
                |_| Permit::Reject,
            )
            .unwrap()
        };
        let proof = check(Contract::default());
        let word = proof.inputs(12).unwrap().stack_word(0).unwrap();
        assert_eq!(
            word.origin,
            (offset == 4).then_some(Origin::Register(Gpr(R::A1)))
        );
        assert_eq!(word.value == RegisterValue::Unknown, offset < 4);
        let required = [(Gpr(R::A1), 48..=49)];
        let bounded = check(Contract {
            requires: &required,
            ..Default::default()
        });
        let bits = bounded.inputs(12).unwrap().stack_word(0).unwrap().bits;
        assert_eq!(bits.masked(0x30), (offset == 4).then_some(0x30));
    }
}

#[test]
fn only_an_exact_little_endian_word_can_address_the_psx_store() {
    let mut code = [
        (
            0,
            I::Addiu {
                rt: R::T0,
                rs: R::ZERO,
                immediate: 0x44,
            },
        ),
        (
            4,
            I::Lw {
                rt: R::T1,
                base: R::T0,
                offset: -4,
            },
        ),
        (8, I::nop()),
        (12, I::Jr { rs: R::RA }),
        (
            16,
            I::Sw {
                rt: R::A0,
                base: R::T1,
                offset: 0,
            },
        ),
    ];
    let table = [(TABLE, WRITABLE.to_le_bytes())];
    let run = |body: &[(u32, I)], pool: &[(u32, [u8; 4])]| {
        let contract = WordContract {
            writes: &[(WRITABLE, Origin::Register(Gpr(R::A0)))],
            ..Default::default()
        };
        verify_psx_with_words(
            &[Function::new(0, body, Contract::default()).with_words(contract)],
            4,
            pool,
            &[WRITABLE],
            |_| Permit::Word(WRITABLE),
        )
    };
    let proof = run(&code, &table).unwrap();
    assert_eq!(
        proof.store(16).unwrap().source,
        Some(Origin::Register(Gpr(R::A0)))
    );
    for bad in [
        &[][..],
        &[(TABLE, WRITABLE.to_be_bytes())],
        &[(TABLE + 4, WRITABLE.to_le_bytes())],
        &[table[0], table[0]],
        &[table[0], (WRITABLE, [0; 4])],
        &[table[0], (4, [0; 4])],
        &[table[0], (TABLE + 2, [0; 4])],
    ] {
        assert!(run(&code, bad).is_err());
    }
    code[2].1 = I::Addu {
        rd: R::A1,
        rs: R::T1,
        rt: R::ZERO,
    };
    assert!(run(&code, &table).is_err());
    code[2].1 = I::nop();
    code[1].1 = I::Lhu {
        rt: R::T1,
        base: R::T0,
        offset: -4,
    };
    assert!(run(&code, &table).is_err());
}

#[test]
fn a_known_write_cannot_claim_to_be_disjoint_from_read_only_data() {
    for offset in -2..=5 {
        let body = [
            (0, I::Jr { rs: R::RA }),
            (
                4,
                I::Sb {
                    rt: R::V0,
                    base: R::ZERO,
                    offset: TABLE as i16 + offset,
                },
            ),
        ];
        let proof = verify_psx_with_words(
            &[Function::new(0, &body, Contract::default())],
            4,
            &[(TABLE, WRITABLE.to_le_bytes())],
            &[],
            |_| Permit::Disjoint,
        );
        assert_eq!(proof.is_err(), (0..4).contains(&offset));
    }
}

#[test]
fn numeric_wrap_and_merge_writes_cannot_hide_overlaps() {
    let run = |op, range| {
        let code = [(0, I::Jr { rs: R::RA }), (4, op)];
        let inputs = [(Gpr(R::T0), range)];
        let contract = Contract {
            requires: &inputs,
            ..Default::default()
        };
        verify_psx_with_words(
            &[Function::new(0, &code, contract)],
            4,
            &[(TABLE, [0; 4])],
            &[],
            |_| Permit::Disjoint,
        )
    };
    let byte = I::Sb {
        rt: R::A0,
        base: R::T0,
        offset: 0x44,
    };
    assert!(run(byte.clone(), 0..=5).is_ok());
    assert!(run(byte.clone(), (u32::MAX - 0x50)..=u32::MAX).is_err());
    assert!(run(byte, (u32::MAX - 3)..=u32::MAX).is_err());
    let merge = I::Swr {
        rt: R::A0,
        base: R::T0,
        offset: 0,
    };
    assert!(run(merge.clone(), 0x3c..=0x3f).is_ok());
    assert!(run(merge, 0x3f..=0x41).is_err());
}

#[test]
fn a_big_endian_pool_pointer_can_name_a_separate_sh2_exchange() {
    let mut body = [
        (
            0,
            H::MovLPcRel {
                rn: S::R1,
                disp: 15,
            },
        ),
        (
            2,
            H::MovLLoad {
                rm: S::R1,
                rn: S::R0,
            },
        ),
        (4, H::Rts),
        (
            6,
            H::MovLStore {
                rm: S::R4,
                rn: S::R1,
            },
        ),
    ];
    let run = |code: &[(u32, H)], bytes| {
        let words = WordContract {
            writes: &[(WRITABLE, Origin::Register(GprH(S::R4)))],
            returns: &[(GprH(S::R0), WRITABLE)],
            ..Default::default()
        };
        verify_sh2_with_words(
            &[Function::new(0, code, Contract::default()).with_words(words)],
            4,
            &[(TABLE, bytes)],
            &[WRITABLE],
            |_| Permit::Word(WRITABLE),
        )
    };
    let proof = run(&body, WRITABLE.to_be_bytes()).unwrap();
    assert_eq!(proof.store(6).unwrap().address, WRITABLE);
    proof
        .graph
        .verify_word_writes(
            0,
            &[program_analysis::calls::word_writes::WordWrite {
                entry: 0,
                site: 6,
                address: WRITABLE,
            }],
        )
        .unwrap();
    assert!(run(&body, WRITABLE.to_le_bytes()).is_err());
    body[3].1 = H::MovLStore {
        rm: S::R0,
        rn: S::R1,
    };
    assert!(run(&body, WRITABLE.to_be_bytes()).is_err());
}

#[test]
fn sh2_still_requires_pc_relative_loads_to_import_literals() {
    let code = [
        (
            0,
            H::MovImm {
                rn: S::R1,
                imm: TABLE as i8,
            },
        ),
        (
            2,
            H::MovLLoad {
                rm: S::R1,
                rn: S::R0,
            },
        ),
        (4, H::Rts),
        (6, H::Nop),
    ];
    let contract = Contract {
        returns: &[(GprH(S::R0), RegisterValue::Constant(WRITABLE))],
        ..Default::default()
    };
    assert!(
        verify_sh2_with_words(
            &[Function::new(0, &code, contract)],
            4,
            &[(TABLE, WRITABLE.to_be_bytes())],
            &[],
            |_| Permit::Reject,
        )
        .is_err()
    );
}
