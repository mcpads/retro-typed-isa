use program_analysis::dispatch::{Sh2ChoiceError, Sh2LongwordChoice as Choice};
use sh2::{Instruction as I, Register as R};

const EXPECTED: Choice = Choice {
    probe: 0x100,
    key: 0x807f_3412,
    equal: 0x100,
    different: 0x206,
};
const POOL: [(u32, [u8; 4]); 3] = [
    (16, [0, 0, 1, 0]),
    (20, [0x80, 0x7f, 0x34, 0x12]),
    (24, [0, 0, 2, 6]),
];

fn code() -> [(u32, I); 8] {
    [
        (0, I::MovLPcRel { disp: 3, rn: R::R1 }),
        (
            2,
            I::MovLLoad {
                rm: R::R1,
                rn: R::R0,
            },
        ),
        (4, I::MovLPcRel { disp: 3, rn: R::R2 }),
        (
            6,
            I::CmpEq {
                rm: R::R2,
                rn: R::R0,
            },
        ),
        (8, I::Bt { disp: 0 }),
        (10, I::MovLPcRel { disp: 3, rn: R::R1 }),
        (12, I::Jmp { rm: R::R1 }),
        (14, I::Nop),
    ]
}

#[test]
fn check_both_edges_before_they_merge() {
    let mut ops = code();
    EXPECTED.verify(&ops, &POOL).unwrap();
    ops[3].1 = I::CmpEq {
        rm: R::R0,
        rn: R::R2,
    };
    EXPECTED.verify(&ops, &POOL).unwrap();
    ops[4].1 = I::Bf { disp: 0 };
    let swapped = Choice {
        equal: EXPECTED.different,
        different: EXPECTED.equal,
        ..EXPECTED
    };
    assert_eq!(
        EXPECTED.verify(&ops, &POOL),
        Err(Sh2ChoiceError::Mapping {
            expected: EXPECTED,
            actual: swapped
        })
    );
    swapped.verify(&ops, &POOL).unwrap();
}

#[test]
fn the_probe_and_destination_can_come_from_different_loads() {
    let mut ops = code().to_vec();
    ops[0].1 = I::MovLPcRel { disp: 4, rn: R::R6 };
    ops[1].1 = I::MovLLoad {
        rm: R::R6,
        rn: R::R6,
    };
    ops[3].1 = I::CmpEq {
        rm: R::R6,
        rn: R::R2,
    };
    ops.insert(3, (6, I::MovLPcRel { disp: 6, rn: R::R1 }));
    for (pc, _) in &mut ops[4..] {
        *pc += 2;
    }
    let mut pool = POOL.to_vec();
    for (pc, _) in &mut pool {
        *pc += 4;
    }
    ops[2].1 = I::MovLPcRel { disp: 4, rn: R::R2 };
    pool.push((32, 0x400u32.to_be_bytes()));
    Choice {
        equal: 0x400,
        ..EXPECTED
    }
    .verify(&ops, &pool)
    .unwrap();
    assert!(EXPECTED.verify(&ops, &pool).is_err());
}

#[test]
fn no_unrelated_or_overwritten_operand_or_changed_transfer() {
    for (i, op) in [
        (0, I::MovLPcRel { disp: 3, rn: R::SP }),
        (
            1,
            I::MovLLoad {
                rm: R::R2,
                rn: R::R0,
            },
        ),
        (
            1,
            I::MovWLoad {
                rm: R::R1,
                rn: R::R0,
            },
        ),
        (
            1,
            I::MovLLoad {
                rm: R::R1,
                rn: R::R1,
            },
        ),
        (
            2,
            I::MovLLoad {
                rm: R::R1,
                rn: R::R2,
            },
        ),
        (2, I::MovLPcRel { disp: 3, rn: R::R0 }),
        (
            3,
            I::CmpEq {
                rm: R::R0,
                rn: R::R0,
            },
        ),
        (
            3,
            I::CmpEq {
                rm: R::R2,
                rn: R::R2,
            },
        ),
        (
            3,
            I::CmpGt {
                rm: R::R2,
                rn: R::R0,
            },
        ),
        (4, I::Bts { disp: 0 }),
        (4, I::Bt { disp: 1 }),
        (5, I::MovLPcRel { disp: 3, rn: R::R2 }),
        (6, I::Jsr { rm: R::R1 }),
        (6, I::Jmp { rm: R::R0 }),
        (7, I::MovImm { imm: 0, rn: R::R1 }),
    ] {
        let mut ops = code();
        ops[i].1 = op;
        assert!(EXPECTED.verify(&ops, &POOL).is_err(), "accepted {i} {op:?}");
    }
    assert!(EXPECTED.verify(&code()[..7], &POOL).is_err());
}

#[test]
fn require_the_real_bytes_and_disjoint_placements() {
    for i in 0..3 {
        let mut pool = POOL.to_vec();
        pool.remove(i);
        assert!(EXPECTED.verify(&code(), &pool).is_err());
        for bit in 0..32 {
            let mut pool = POOL;
            pool[i].1[bit / 8] ^= 1 << (bit % 8);
            assert!(EXPECTED.verify(&code(), &pool).is_err());
        }
    }
    for address in [0, 14, 16, 26, 0x201] {
        let mut pool = POOL;
        let claim = Choice {
            different: address,
            ..EXPECTED
        };
        pool[2].1 = address.to_be_bytes();
        assert_eq!(claim.verify(&code(), &pool), Err(Sh2ChoiceError::Placement));
    }
    for address in [4, 16, 0x102] {
        let mut pool = POOL;
        let claim = Choice {
            probe: address,
            equal: address,
            ..EXPECTED
        };
        pool[0].1 = address.to_be_bytes();
        assert_eq!(claim.verify(&code(), &pool), Err(Sh2ChoiceError::Placement));
    }
    for extra in [2, 8, 20, 0x100] {
        let mut pool = POOL.to_vec();
        pool.push((extra, [0; 4]));
        assert!(EXPECTED.verify(&code(), &pool).is_err());
    }
    let mut ops = code();
    ops[6].0 += 2;
    assert!(EXPECTED.verify(&ops, &POOL).is_err());
    let mut ops = code();
    for (pc, _) in &mut ops {
        *pc += 0xffff_fff0;
    }
    assert_eq!(EXPECTED.verify(&ops, &POOL), Err(Sh2ChoiceError::Placement));
}
