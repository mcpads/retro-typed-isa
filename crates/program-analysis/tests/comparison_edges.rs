use program_analysis::{
    ByteSpan,
    calls::{Contract, Function, verify_psx},
};
use psx_r3000a::{Instruction as I, Location as L, Register as R};

const BASE: u32 = 0x2000_0000;
fn add(rt: R, rs: R, immediate: i16) -> I {
    I::Addiu { rt, rs, immediate }
}
fn copy(limit: i16, signed: bool) -> Vec<(u32, I)> {
    let (rt, rs, immediate) = (R::T1, R::T0, limit);
    [
        add(R::T0, R::ZERO, 0),
        I::Lui {
            rt: R::T2,
            immediate: (BASE >> 16) as u16,
        },
        I::Addu {
            rd: R::T2,
            rs: R::T0,
            rt: R::T2,
        },
        I::Sb {
            rt: R::A0,
            base: R::T2,
            offset: 12,
        },
        add(R::T0, R::T0, 1),
        if signed {
            I::Slti { rt, rs, immediate }
        } else {
            I::Sltiu { rt, rs, immediate }
        },
        I::Bne {
            rs: R::T1,
            rt: R::ZERO,
            target: 4,
        },
        add(R::T1, R::ZERO, 0),
        I::Jr { rs: R::RA },
        I::nop(),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, op)| (4 * i as u32, op))
    .collect()
}

fn fits(body: &[(u32, I)], capacity: u32) -> bool {
    let storage = ByteSpan::new(BASE + 12, capacity).unwrap();
    verify_psx(&[Function::new(0, body, Contract::default())], 8, |s| {
        let L::Memory(m) = s.location else {
            return false;
        };
        s.before
            .get(&L::Gpr(m.base))
            .access_span(i32::from(m.displacement), u32::from(m.byte_len))
            .is_some_and(|span| storage.contains(span))
    })
    .is_ok()
}

#[test]
fn a_counted_store_must_fit_for_each_signed_and_unsigned_limit() {
    for signed in [false, true] {
        for n in 1..=16 {
            let body = copy(n, signed);
            for capacity in 1..=16 {
                assert_eq!(
                    fits(&body, capacity),
                    capacity >= n as u32,
                    "limit {n}, signed {signed}, capacity {capacity}"
                );
            }
        }
    }
}

#[test]
fn overwrites_wrong_polarity_and_unrelated_conditions_cannot_bound_an_index() {
    for (index, bad) in [
        (
            5,
            I::Slti {
                rt: R::T1,
                rs: R::T3,
                immediate: 4,
            },
        ),
        (
            5,
            I::Slti {
                rt: R::T0,
                rs: R::T0,
                immediate: 4,
            },
        ),
        (
            6,
            I::Bne {
                rs: R::T2,
                rt: R::ZERO,
                target: 4,
            },
        ),
        (
            6,
            I::Beq {
                rs: R::T1,
                rt: R::ZERO,
                target: 4,
            },
        ),
        (7, add(R::T0, R::T0, 1)),
        (7, add(R::T0, R::ZERO, 7)),
        (
            7,
            I::Lw {
                rt: R::T0,
                base: R::A0,
                offset: 0,
            },
        ),
    ] {
        let mut body = copy(4, true);
        body[index].1 = bad;
        // An aliased comparison actually writes 0 or 1. Use an unrelated
        // flag and a one-byte region for this case.
        let capacity = if matches!(body[index].1, I::Slti { rt: R::T0, .. }) {
            1
        } else {
            4
        };
        assert!(
            !fits(&body, capacity),
            "accepted {index} {:?}",
            body[index].1
        );
    }
}

#[test]
fn the_taken_test_cannot_narrow_the_fallthrough_or_a_negative_signed_input() {
    let mut ops = copy(4, true);
    ops[6].1 = I::Bne {
        rs: R::T1,
        rt: R::ZERO,
        target: 32,
    };
    ops[7].1 = I::nop();
    ops.truncate(8);
    ops.extend([
        (
            32,
            I::Lui {
                rt: R::T2,
                immediate: (BASE >> 16) as u16,
            },
        ),
        (
            36,
            I::Addu {
                rd: R::T2,
                rs: R::T0,
                rt: R::T2,
            },
        ),
        (
            40,
            I::Sb {
                rt: R::A0,
                base: R::T2,
                offset: 12,
            },
        ),
        (44, I::Jr { rs: R::RA }),
        (48, I::nop()),
    ]);
    ops[4].1 = add(R::T0, R::ZERO, 5);
    assert!(!fits(&ops, 4));
    // Branch and fallthrough now differ. A negative value is below a
    // positive signed limit, but cannot index an unsigned allocation.
    ops[4].1 = add(R::T0, R::ZERO, -1);
    ops[6].1 = I::Bne {
        rs: R::T1,
        rt: R::ZERO,
        target: 36,
    };
    ops[7].1 = I::Lui {
        rt: R::T2,
        immediate: (BASE >> 16) as u16,
    };
    ops[8].1 = add(R::T0, R::ZERO, 0);
    assert!(!fits(&ops, 4));
}
