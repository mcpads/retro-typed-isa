use program_analysis::writes::{
    Sh2WordAddress as Address, Sh2WordError as Error, Sh2WordOp as Op, Sh2WordStore as Store,
};
use sh2::{Instruction as I, Register as R};

const STORE: Store<'_> = Store {
    source: R::R4,
    operations: &[
        Op::MultiplyUnsigned(R::R5),
        Op::Add(R::R6),
        Op::Mask {
            address: 0x30,
            bits: 0xc003,
        },
    ],
    destination: Address::Indexed {
        base: R::R7,
        index: R::R8,
    },
    branch: Some(0x40),
};
const POOL: [(u32, [u8; 2]); 1] = [(0x30, [0xc0, 3])];

fn code() -> [(u32, I); 9] {
    [
        (
            0x10,
            I::MovWLoad {
                rm: R::R4,
                rn: R::R1,
            },
        ),
        (
            0x12,
            I::MulU {
                rm: R::R5,
                rn: R::R1,
            },
        ),
        (
            0x14,
            I::MovReg {
                rm: R::R8,
                rn: R::R0,
            },
        ),
        (0x16, I::StsMacl { rn: R::R3 }),
        (
            0x18,
            I::Add {
                rm: R::R6,
                rn: R::R3,
            },
        ),
        (0x1a, I::MovWPcRel { disp: 9, rn: R::R1 }),
        (
            0x1c,
            I::And {
                rm: R::R1,
                rn: R::R3,
            },
        ),
        (0x1e, I::Bra { disp: 15 }),
        (
            0x20,
            I::MovWR0StoreIndexed {
                rm: R::R3,
                rn: R::R7,
            },
        ),
    ]
}

#[test]
fn all_inputs_and_the_low_word_must_reach_the_slot() {
    STORE.verify(&code(), &POOL).unwrap();
    for i in 0..9 {
        let mut ops = code();
        ops[i].1 = I::Nop;
        assert!(
            STORE.verify(&ops, &POOL).is_err(),
            "missing instruction {i}"
        );
    }
    for i in 0..16 {
        let rm = R::new(i).unwrap();
        let mut ops = code();
        ops[8].1 = I::MovWR0StoreIndexed { rm, rn: R::R7 };
        assert_eq!(STORE.verify(&ops, &POOL).is_ok(), rm == R::R3);
    }
    let mut ops = code();
    ops[1].1 = I::MulU {
        rm: R::R1,
        rn: R::R5,
    };
    ops[4].1 = I::Add {
        rm: R::R3,
        rn: R::R6,
    };
    ops[6].1 = I::And {
        rm: R::R6,
        rn: R::R1,
    };
    ops[8].1 = I::MovWR0StoreIndexed {
        rm: R::R1,
        rn: R::R7,
    };
    STORE.verify(&ops, &POOL).unwrap();
}

#[test]
fn matching_register_names_do_not_prove_matching_values() {
    for (i, op) in [
        (
            0,
            I::MovWLoad {
                rm: R::R5,
                rn: R::R1,
            },
        ),
        (
            1,
            I::MulU {
                rm: R::R6,
                rn: R::R1,
            },
        ),
        (
            1,
            I::MulU {
                rm: R::R5,
                rn: R::R5,
            },
        ),
        (
            2,
            I::MovReg {
                rm: R::R9,
                rn: R::R0,
            },
        ),
        (
            3,
            I::MovReg {
                rm: R::R1,
                rn: R::R3,
            },
        ),
        (
            4,
            I::Add {
                rm: R::R5,
                rn: R::R3,
            },
        ),
        (
            5,
            I::MovWPcRel {
                disp: 10,
                rn: R::R1,
            },
        ),
        (
            6,
            I::And {
                rm: R::R0,
                rn: R::R3,
            },
        ),
        (7, I::Bra { disp: 14 }),
        (
            8,
            I::MovWStore {
                rm: R::R3,
                rn: R::R7,
            },
        ),
        (
            8,
            I::MovWR0StoreIndexed {
                rm: R::R3,
                rn: R::R6,
            },
        ),
    ] {
        let mut ops = code();
        ops[i].1 = op;
        assert!(
            STORE
                .verify(&ops, &[(0x30, POOL[0].1), (0x32, POOL[0].1)])
                .is_err(),
            "accepted {i} {op:?}"
        );
    }
    let mut ops = code();
    ops[5].1 = I::StsMacl { rn: R::R3 };
    let claim = Store {
        operations: &STORE.operations[..2],
        branch: None,
        ..STORE
    };
    ops[6].1 = ops[8].1;
    assert_eq!(claim.verify(&ops[..7], &[]), Err(Error::Store(0x1c)));
}

#[test]
fn a_load_increment_store_must_update_the_same_pointer() {
    let mut ops = [
        (
            0,
            I::MovWLoad {
                rm: R::R6,
                rn: R::R1,
            },
        ),
        (2, I::AddImm { imm: -1, rn: R::R1 }),
        (
            4,
            I::MovReg {
                rm: R::R1,
                rn: R::R2,
            },
        ),
        (
            6,
            I::MovWStore {
                rm: R::R2,
                rn: R::R6,
            },
        ),
    ];
    let claim = Store {
        source: R::R6,
        operations: &[Op::AddImmediate(-1)],
        destination: Address::Register(R::R6),
        branch: None,
    };
    claim.verify(&ops, &[]).unwrap();
    ops[3].1 = I::MovWStore {
        rm: R::R2,
        rn: R::R7,
    };
    assert_eq!(claim.verify(&ops, &[]), Err(Error::Store(6)));
    ops[2].1 = I::MovReg {
        rm: R::R1,
        rn: R::R6,
    };
    ops[3].1 = I::MovWStore {
        rm: R::R1,
        rn: R::R6,
    };
    assert_eq!(claim.verify(&ops, &[]), Err(Error::Store(6)));
    ops[1].1 = I::AddImm { imm: 1, rn: R::R1 };
    assert_eq!(claim.verify(&ops, &[]), Err(Error::Operation(2)));
}

#[test]
fn reject_incomplete_pools_aliases_wrap_and_wrong_exits() {
    for pool in [
        vec![],
        vec![(0x30, [3, 0xc0])],
        vec![POOL[0]; 2],
        vec![POOL[0], (0x21, [0; 2])],
        vec![POOL[0], (0x20, [0; 2])],
        vec![POOL[0], (0x40, [0; 2])],
    ] {
        assert!(STORE.verify(&code(), &pool).is_err());
    }
    for n in 0..code().len() {
        assert!(STORE.verify(&code()[..n], &POOL).is_err());
    }
    for (exit, disp) in [(0x10, -9), (0x20, -1), (0x30, 7), (0xffff_fffe, -18)] {
        let mut ops = code();
        ops[7].1 = I::Bra { disp };
        assert!(
            Store {
                branch: Some(exit),
                ..STORE
            }
            .verify(&ops, &POOL)
            .is_err()
        );
    }
    let mut ops = code();
    ops[1].0 += 2;
    assert_eq!(STORE.verify(&ops, &POOL), Err(Error::Placement));
    assert!(
        Store {
            branch: None,
            ..STORE
        }
        .verify(&code(), &POOL)
        .is_err()
    );
}
