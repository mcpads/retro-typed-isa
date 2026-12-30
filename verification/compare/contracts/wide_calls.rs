//! Independent, hand-encoded programs for ContractInputs.WideCalls.
//! NEC VR43xx ch. 16 and EE Core Instruction Set Manual v6.0, operation
//! pages cited in Proofs.WideCalls. No assembler or encoder in the fixtures.
use super::Rows;
use program_analysis::calls::wide::{
    Call, Contract, Function, Output, Proof, verify_r5900, verify_vr4300,
};
use std::fmt::Debug;

const ADJUST: u32 = 0x67bd_0000; // DADDIU sp,sp,imm
const SAVE: u32 = 0xffbf_0000; // SD ra,disp(sp)
const RESTORE: u32 = 0xdfbf_0000; // LD ra,disp(sp)
const JAL: u32 = 0x0c00_0800;
const JR: u32 = 0x03e0_0008;
const ROOT: u64 = 0xffff_ffff_8000_1000;

struct Trial<'a, R> {
    words: &'a [u32],
    caller: Contract<'a, R>,
    child: Contract<'a, R>,
    standalone: bool,
    body: Option<&'a [u32]>,
    alignment: u32,
}

impl<R> Default for Trial<'_, R> {
    fn default() -> Self {
        Self {
            words: &[],
            caller: Contract::default(),
            child: Contract::default(),
            standalone: false,
            body: None,
            alignment: 16,
        }
    }
}

fn run<A: Copy + Ord + Debug, I, R: Copy>(
    trial: Trial<'_, R>,
    pc: A,
    target: A,
    place: impl Fn(A, usize, u32) -> (A, I),
    verify: impl FnOnce(&[Function<'_, A, I, R>], u32) -> Option<Proof<A>>,
) -> Option<(u32, u32)> {
    let code = |base, words: &[u32]| {
        words
            .iter()
            .enumerate()
            .map(|(i, &w)| place(base, i, w))
            .collect::<Vec<_>>()
    };
    let root = code(pc, trial.words);
    let leaf = trial.body.map(|words| code(target, words));
    let mut caller = Function::new(pc, &root, trial.caller);
    if trial.standalone {
        let proof = verify(&[caller], trial.alignment)?;
        assert!(proof.calls(pc).unwrap().is_empty());
        return Some((0, proof.stack(pc).unwrap().bound().unwrap()));
    }
    let indirect = [(root[2].0, target)];
    if trial.words[2] != JAL {
        caller = caller.with_indirect_calls(&indirect);
    }
    let child = match &leaf {
        Some(code) => Function::new(target, code, trial.child),
        None => Function::external(target, trial.child),
    };
    let proof = verify(&[caller, child], trial.alignment)?;
    let [
        Call {
            site,
            target: callee,
            depth,
        },
    ] = *proof.calls(pc).unwrap()
    else {
        panic!()
    };
    assert_eq!((site, callee), (root[2].0, target));
    let stack = proof.stack(pc).unwrap();
    assert_eq!(stack.bound().is_none(), leaf.is_none());
    Some((depth, stack.checked()))
}

fn cases<R: Copy>(
    rows: &mut Rows,
    cpu: u32,
    [ra, s0, t9, a0, a1]: [R; 5],
    check: impl Fn(Trial<'_, R>) -> Option<(u32, u32)>,
) {
    let sizes: &[_] = if cpu == 2 { &[4, 8, 16] } else { &[4, 8] };
    for &size in sizes {
        let (store, load) = match size {
            4 => (0xafbf_0000, 0x8fbf_0000),
            8 => (SAVE, RESTORE),
            16 => (0x7fbf_0000, 0x7bbf_0000),
            _ => unreachable!(),
        };
        for off in [0, 4, 8, 12, 16, 24, 31, 32] {
            for lent in [0, 1, 8, 9, 16, 17, 24, 25, 32, 33] {
                for word in 0..=u32::from(size == 4) {
                    for keep in 0..=1 {
                        let actual = check(Trial {
                            words: &[
                                ADJUST | 0xffe0,
                                store | off,
                                JAL,
                                0,
                                load | off,
                                JR,
                                ADJUST | 32,
                            ],
                            caller: Contract {
                                word_inputs: &[ra][..word as usize],
                                preserves: &[ra][..keep as usize],
                                ..Default::default()
                            },
                            child: Contract {
                                stack_arguments: lent,
                                ..Default::default()
                            },
                            ..Default::default()
                        });
                        rows.check(
                            "wide-save",
                            &[cpu, size, off, lent, word, keep],
                            [actual.is_some() as u32],
                        );
                    }
                }
            }
        }
    }
    let (dest, link, opposite) = if cpu == 2 {
        (0x8000_2000, 0x8000_1010, 0xffff_ffff_8000_1010)
    } else {
        (0xffff_ffff_8000_2000, 0xffff_ffff_8000_1010, 0x8000_1010)
    };
    for alias in 0..=1 {
        let src = dest ^ (u64::from(alias) << 32);
        for (slot, op) in [0, 0x3419_0001, 0x03e0_2025, 0x341f_0001]
            .into_iter()
            .enumerate()
        {
            for (demand, value) in [7, link, opposite].into_iter().enumerate() {
                let actual = check(Trial {
                    words: &[
                        ADJUST | 0xfff0,
                        SAVE | 8,
                        0x0320_f809,
                        op,
                        RESTORE | 8,
                        JR,
                        ADJUST | 16,
                    ],
                    caller: Contract {
                        requires: &[(t9, src..=src), (a0, 7..=7)],
                        ..Default::default()
                    },
                    child: Contract {
                        requires: &[(a0, value..=value)],
                        ..Default::default()
                    },
                    body: Some(&[JR, 0]),
                    ..Default::default()
                });
                rows.check(
                    "wide-slot",
                    &[cpu, alias, slot as u32, demand as u32],
                    [actual.is_some() as u32],
                );
            }
        }
    }
    for extra in [0u32, 4, 8, 16, 32] {
        for alignment in [8, 16] {
            for short in 0..=1 {
                let adjust_slot = ADJUST | (extra.wrapping_neg() & 0xffff);
                let actual = check(Trial {
                    words: &[
                        ADJUST | 0xfff0,
                        SAVE | 8,
                        JAL,
                        adjust_slot,
                        RESTORE | (8 + extra),
                        JR,
                        ADJUST | (16 + extra - 4 * short),
                    ],
                    body: Some(&[ADJUST | 0xffe0, JR, ADJUST | 32]),
                    alignment,
                    ..Default::default()
                });
                rows.check(
                    "wide-depth",
                    &[cpu, extra, alignment, short],
                    actual.map_or_else(|| vec![0], |(depth, total)| vec![1, depth, total]),
                );
            }
        }
    }
    for hit in [7, 8, 11, 12, 15] {
        // LD and both word offsets for LW and LWU respectively.
        for (op, read) in [
            RESTORE | 8,
            0x8fbf_0008,
            0x8fbf_000c,
            0x9fbf_0008,
            0x9fbf_000c,
        ]
        .into_iter()
        .enumerate()
        {
            for word in 0..=1 {
                for keep in 0..=1 {
                    let result = check(Trial {
                        words: &[
                            ADJUST | 0xfff0,
                            SAVE | 8,
                            0xa3a0_0000 | hit,
                            read,
                            JR,
                            ADJUST | 16,
                        ],
                        caller: Contract {
                            word_inputs: &[ra][..word as usize],
                            preserves: &[ra][..keep as usize],
                            ..Default::default()
                        },
                        standalone: true,
                        ..Default::default()
                    });
                    rows.check(
                        "wide-reload",
                        &[cpu, hit, op as u32, word, keep],
                        [result.is_some() as u32],
                    );
                }
            }
        }
    }
    for left in [0, 7, 65535] {
        for right in [0, 8, 65535, 65536] {
            let other = if right > 65535 {
                0
            } else {
                0x3404_0000 | right
            };
            for (lo, hi) in [(0, 0), (0, 65535), (7, 8), (8, 65535)] {
                let result = check(Trial {
                    words: &[0x50a0_0002, 0x3404_0000 | left, other, JR, 0],
                    caller: Contract {
                        returns: &[(a0, Output::Range(u64::from(lo)..=u64::from(hi)))],
                        ..Default::default()
                    },
                    standalone: true,
                    ..Default::default()
                });
                rows.check(
                    "wide-join",
                    &[cpu, left, right, lo, hi],
                    [result.is_some() as u32],
                );
            }
        }
    }
    // OR, ADDU, ADDIU and SLL zero. All use a1 as input and a0 as destination.
    for (op, word) in [0x00a0_2025, 0x00a0_2021, 0x24a4_0000, 0x0005_2000]
        .into_iter()
        .enumerate()
    {
        for input in 0..=1 {
            for wants_word in 0..=1 {
                let outputs = [(a0, Output::Entry(a1))];
                let arguments = [a1];
                let root = Contract {
                    word_inputs: &arguments[..input as usize],
                    returns: if wants_word == 0 { &outputs } else { &[] },
                    ..Default::default()
                };
                let call = [
                    ADJUST | 0xfff0,
                    SAVE | 8,
                    JAL,
                    word,
                    RESTORE | 8,
                    JR,
                    ADJUST | 16,
                ];
                let leaf = [JR, word];
                let result = check(Trial {
                    words: if wants_word == 0 { &leaf } else { &call },
                    caller: root,
                    child: Contract {
                        word_inputs: &[a0],
                        ..Default::default()
                    },
                    standalone: wants_word == 0,
                    ..Default::default()
                });
                rows.check(
                    "wide-copy",
                    &[cpu, op as u32, input, wants_word],
                    [result.is_some() as u32],
                );
            }
        }
    }
    if cpu != 2 {
        return;
    }
    for (size, store, load) in [
        (8, 0xffb0_0010, 0xdfb0_0010),
        (16, 0x7fb0_0010, 0x7bb0_0010),
    ] {
        for lent in [0, 16, 17, 24, 25, 32] {
            for high in 0..=1 {
                for claim in 1..=3 {
                    let actual = check(Trial {
                        // Preserve the standard call site index by saving s0 in the slot.
                        words: &[
                            ADJUST | 0xffd0,
                            SAVE | 40,
                            JAL,
                            store,
                            load,
                            RESTORE | 40,
                            JR,
                            ADJUST | 48,
                        ],
                        caller: Contract {
                            preserves: &[s0][..(claim & 1) as usize],
                            preserves_upper: &[s0][..(claim >> 1) as usize],
                            ..Default::default()
                        },
                        child: Contract {
                            stack_arguments: lent,
                            preserves_upper: &[s0][..high as usize],
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                    rows.check(
                        "wide-halves",
                        &[size, lent, high, claim],
                        [actual.is_some() as u32],
                    );
                }
            }
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    use vr4300::{GeneralRegister as V, StatusFr};
    for (cpu, fr) in [(0, StatusFr::Zero), (1, StatusFr::One)] {
        cases(rows, cpu, [V::RA, V::S0, V::T9, V::A0, V::A1], |trial| {
            run(
                trial,
                ROOT,
                ROOT + 0x1000,
                |base, i, w| {
                    let pc = base + 4 * i as u64;
                    (pc, vr4300::decode_word(w, pc, fr).unwrap())
                },
                |f, a| verify_vr4300(f, a, fr).ok(),
            )
        });
    }
    use r5900::GeneralRegister as E;
    cases(rows, 2, [E::RA, E::S0, E::T9, E::A0, E::A1], |trial| {
        run(
            trial,
            0x8000_1000u32,
            0x8000_2000,
            |base, i, w| {
                let pc = base + 4 * i as u32;
                (pc, r5900::decode_word(w, pc).unwrap())
            },
            |f, a| verify_r5900(f, a).ok(),
        )
    });
}
