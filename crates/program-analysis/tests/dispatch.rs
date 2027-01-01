use program_analysis::{
    RegisterProfile,
    dispatch::{Error, PsxTable, verify_psx},
};
use psx_r3000a::{Instruction as I, PsxR3000A as Cpu, Register as R};
use typed_isa_core::FlowGraph;

const BASE: u32 = 0x200;
const FALLBACK: u32 = 0x100;
const CASES: [u32; 4] = [0x80, 0x90, 0x80, 0xc0];

fn placed(ops: impl IntoIterator<Item = I>) -> Vec<(u32, I)> {
    ops.into_iter()
        .enumerate()
        .map(|(i, op)| (i as u32 * 4, op))
        .collect()
}

fn code(n: i16) -> Vec<(u32, I)> {
    placed([
        I::Sltiu {
            rs: R::A0,
            rt: R::T0,
            immediate: n,
        },
        I::Beq {
            rs: R::T0,
            rt: R::ZERO,
            target: FALLBACK,
        },
        I::Sll {
            rd: R::T0,
            rt: R::A0,
            shift: 2,
        },
        I::Lui {
            rt: R::T1,
            immediate: 0,
        },
        I::Addu {
            rd: R::T1,
            rs: R::T1,
            rt: R::T0,
        },
        I::Lw {
            rt: R::T0,
            base: R::T1,
            offset: BASE as i16,
        },
        I::nop(),
        I::Jr { rs: R::T0 },
        I::nop(),
    ])
}

fn bytes(rows: &[u32]) -> Vec<u8> {
    rows.iter().flat_map(|p| p.to_le_bytes()).collect()
}

#[test]
fn prove_each_index_including_shared_tails_and_the_default_arm() {
    for n in 1..=35 {
        let body = code(n);
        let rows = CASES
            .into_iter()
            .cycle()
            .take(n as usize)
            .collect::<Vec<_>>();
        let table = bytes(&rows);
        let proof = verify_psx(&body, BASE, &table, &rows, FALLBACK).unwrap();
        assert_eq!(proof.selector(), R::A0);
        assert_eq!(proof.jump(), 28);
        assert_eq!(proof.cases(), rows);
        for (i, &pc) in rows.iter().enumerate() {
            assert_eq!(proof.destination(i as u32), pc);
        }
        for outside in [n as u32, 0x8000_0000, u32::MAX] {
            assert_eq!(proof.destination(outside), FALLBACK);
        }
        let graph = FlowGraph::<Cpu>::propagate_with_slots(&body, 0, Cpu::slot).unwrap();
        assert_eq!(graph.opaque_exits().collect::<Vec<_>>(), [8]);
        assert!(graph.successors(8).unwrap().is_empty());
    }
}

#[test]
fn a_branch_slot_can_save_a_register_and_an_alias_does_not_rebase_entries() {
    let mut ops: Vec<_> = code(4).into_iter().map(|(_, i)| i).collect();
    let shift = ops[2].clone();
    ops[2] = I::Sw {
        rt: R::S0,
        base: R::SP,
        offset: 12,
    };
    ops[3] = I::Addiu {
        rt: R::T1,
        rs: R::ZERO,
        immediate: BASE as i16,
    };
    ops.insert(4, shift);
    ops[6] = I::Lw {
        rt: R::T0,
        base: R::T1,
        offset: 0,
    };
    ops[7] = I::Addiu {
        rt: R::V0,
        rs: R::A0,
        immediate: 7,
    };
    // The destination has already been sampled when the JR slot runs.
    ops[9] = I::Addiu {
        rt: R::T0,
        rs: R::ZERO,
        immediate: 0,
    };
    for bias in [0, 0x2000_0000] {
        let mut body = placed(ops.clone());
        for (pc, op) in &mut body {
            *pc += bias;
            if let I::Beq { target, .. } = op {
                *target += bias;
            }
        }
        let d = verify_psx(&body, BASE, &bytes(&CASES), &CASES, FALLBACK + bias).unwrap();
        assert_eq!(d.destination(0), CASES[0]);
        assert_eq!(d.destination(4), FALLBACK + bias);
    }
}

#[test]
fn a_decodable_sequence_cannot_substitute_an_unrelated_guard_load_or_jump() {
    let mut body = code(4);
    let run = |ops: &[(u32, I)]| verify_psx(ops, BASE, &bytes(&CASES), &CASES, FALLBACK);
    for (pos, op) in [
        (
            0,
            I::Slti {
                rs: R::A0,
                rt: R::T0,
                immediate: 4,
            },
        ),
        (
            0,
            I::Sltiu {
                rs: R::A0,
                rt: R::A0,
                immediate: 4,
            },
        ),
        (
            0,
            I::Sltiu {
                rs: R::A0,
                rt: R::T0,
                immediate: -1,
            },
        ),
        (
            1,
            I::Bne {
                rs: R::T0,
                rt: R::ZERO,
                target: FALLBACK,
            },
        ),
        (
            1,
            I::Beq {
                rs: R::T1,
                rt: R::ZERO,
                target: FALLBACK,
            },
        ),
        (
            1,
            I::Beq {
                rs: R::T0,
                rt: R::ZERO,
                target: FALLBACK + 4,
            },
        ),
        (
            2,
            I::Sll {
                rd: R::T0,
                rt: R::A0,
                shift: 3,
            },
        ),
        (
            2,
            I::Sll {
                rd: R::T0,
                rt: R::A1,
                shift: 2,
            },
        ),
        (
            3,
            I::Sw {
                rt: R::A0,
                base: R::T1,
                offset: 4,
            },
        ),
        (
            5,
            I::Lw {
                rt: R::T0,
                base: R::T1,
                offset: BASE as i16 + 4,
            },
        ),
        (
            5,
            I::Lhu {
                rt: R::T0,
                base: R::T1,
                offset: BASE as i16,
            },
        ),
        (
            6,
            I::Addu {
                rd: R::T2,
                rs: R::T0,
                rt: R::ZERO,
            },
        ),
        (
            6,
            I::Addiu {
                rt: R::T0,
                rs: R::ZERO,
                immediate: 0,
            },
        ),
        (7, I::Jr { rs: R::T1 }),
        (
            7,
            I::Jalr {
                rs: R::T0,
                rd: R::RA,
            },
        ),
        (8, I::Jr { rs: R::RA }),
    ] {
        let prev = std::mem::replace(&mut body[pos].1, op);
        assert!(run(&body).is_err(), "accepted {:?}", body[pos]);
        body[pos].1 = prev;
    }
    for end in 0..body.len() {
        assert!(run(&body[..end]).is_err());
    }
    let mut wrong_stride = body.clone();
    wrong_stride[2].1 = I::Sll {
        rd: R::T0,
        rt: R::A0,
        shift: 1,
    };
    assert_eq!(run(&wrong_stride), Err(Error::Path(1)));
    body[6].0 += 4;
    assert_eq!(run(&body), Err(Error::Placement));
}

#[test]
fn the_loaded_target_must_survive_until_the_jump_is_sampled() {
    let mut ops: Vec<_> = code(4).into_iter().map(|(_, op)| op).collect();
    let check = |ops: &[I]| {
        verify_psx(
            &placed(ops.iter().cloned()),
            BASE,
            &bytes(&CASES),
            &CASES,
            FALLBACK,
        )
    };
    ops.remove(6);
    assert!(check(&ops).is_err()); // no intervening instruction
    ops.insert(6, I::nop());
    ops.insert(
        7,
        I::Addiu {
            rt: R::T0,
            rs: R::ZERO,
            immediate: CASES[0] as i16,
        },
    );
    assert_eq!(check(&ops), Err(Error::Path(0)));
    ops.swap(7, 9);
    assert_eq!(check(&ops).unwrap().cases(), CASES);
    ops[9] = I::Sll {
        rd: R::ZERO,
        rt: R::ZERO,
        shift: 32,
    };
    assert!(check(&ops).is_err()); // even a dead write has to encode
}

#[test]
fn the_default_must_be_encodable_and_outside_both_ranges() {
    for fallback in [8, 12, BASE, BASE + 4, 0x101, 0x20010] {
        let mut ops = code(4);
        ops[1].1 = I::Beq {
            rs: R::ZERO,
            rt: R::T0,
            target: fallback,
        };
        assert!(verify_psx(&ops, BASE, &bytes(&CASES), &CASES, fallback).is_err());
    }
}

#[test]
fn exact_rows_are_ordered_and_separate_from_the_code() {
    let ops = code(4);
    for table in [
        bytes(&CASES[..3]),
        bytes(&[CASES[0], CASES[1], CASES[2], CASES[3], 0]),
        bytes(&[CASES[1], CASES[0], CASES[2], CASES[3]]),
        CASES.into_iter().flat_map(u32::to_be_bytes).collect(),
    ] {
        assert!(verify_psx(&ops, BASE, &table, &CASES, FALLBACK).is_err());
    }
    for base in [BASE + 2, 4, u32::MAX - 3] {
        assert_eq!(
            verify_psx(&ops, base, &bytes(&CASES), &CASES, FALLBACK),
            Err(Error::Placement)
        );
    }
    for target in [0, 8, 32, BASE, BASE + 12, 0x81] {
        let mut rows = CASES;
        rows[2] = target;
        assert_eq!(
            verify_psx(&ops, BASE, &bytes(&rows), &rows, FALLBACK),
            Err(Error::Destination { index: 2, target })
        );
    }
}

#[test]
fn each_row_needs_its_own_address_even_when_both_targets_match() {
    // A fixed negative offset from zero names the final word. With a
    // two-word table the same address on both paths cannot prove row 1.
    for (n, base) in [(1, 0xffff_fffc), (2, 0xffff_fff8)] {
        let mut body = code(n);
        body[5].1 = I::Lw {
            rt: R::T0,
            base: R::ZERO,
            offset: base as i16,
        };
        let expected = vec![0x80; n as usize];
        let table = PsxTable {
            code: &body,
            base,
            bytes: &bytes(&expected),
            expected: &expected,
            fallback: FALLBACK,
        };
        let result = table.verify();
        if n == 1 {
            let proof = result.unwrap();
            assert_eq!(proof.destination(0), 0x80);
            assert_eq!(proof.destination(1), FALLBACK);
        } else {
            assert_eq!(result, Err(Error::Path(1)));
        }
    }
}
