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
