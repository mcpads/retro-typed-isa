//! Scalar PSP convention. MIPS32 Vol. II ADDIU, SW, LW, JAL, JALR and JR.
//! Link = PC+8. A jump samples its source before its mandatory slot.
//! Stack alignment and the choice of saved registers are caller contracts.
use allegrex::{
    GeneralRegister as R, Instruction as I,
    Location::{self as L, GeneralRegister as G},
};
use program_analysis::calls::{
    Call, Contract, Function, Region, verify_allegrex, verify_allegrex_region,
};

fn code(pc: u32, words: &[u32]) -> Vec<(u32, I)> {
    words
        .iter()
        .enumerate()
        .map(|(i, &word)| {
            let at = pc + 4 * i as u32;
            (at, allegrex::decode_word(word, at).unwrap())
        })
        .collect()
}
const RETURN: u32 = 0x03e0_0008;
const JAL: u32 = 0x0c00_0800;
const ALLOC: u32 = 0x27bd_fff0;
const SAVE: u32 = 0xafbf_0000;
const RESTORE: u32 = 0x8fbf_0000;
const FREE: u32 = 0x27bd_0010;
fn function(ops: &[(u32, I)]) -> Function<'_, I, L> {
    Function::new(0x1000, ops, Contract::default())
}
fn ext() -> Function<'static, I, L> {
    Function::external(0x2000, Contract::default())
}
fn allowed(words: &[u32]) -> bool {
    verify_allegrex(&[function(&code(0x1000, words)), ext()], 16, |_| false).is_ok()
}

#[test]
fn restore_uses_the_same_word_in_a_live_frame() {
    for save in 0..=16 {
        for load in 0..=16 {
            let words = [ALLOC, SAVE | save, JAL, 0, RESTORE | load, RETURN, FREE];
            let expected = save < 16 && save % 4 == 0 && load == save;
            assert_eq!(allowed(&words), expected, "save {save} load {load}");
        }
    }
    // Every byte of the saved word must survive, even on a partial store.
    for offset in 0..16 {
        let words = [
            ALLOC,
            SAVE | 8,
            JAL,
            0,
            0xa3a0_0000 | offset,
            RESTORE | 8,
            RETURN,
            FREE,
        ];
        assert_eq!(allowed(&words), !(8..12).contains(&offset), "byte {offset}");
    }
}
#[test]
fn link_save_in_a_call_slot_and_restore_in_a_return_slot_are_too_late() {
    assert!(allowed(&[ALLOC, SAVE, JAL, 0, RESTORE, RETURN, FREE]));
    for words in [
        [ALLOC, 0, JAL, SAVE, RESTORE, RETURN, FREE],
        [ALLOC, SAVE, JAL, 0, 0, RETURN, RESTORE],
        [ALLOC, SAVE, JAL, 0x341f_0001, RESTORE, RETURN, FREE],
        [ALLOC, SAVE, JAL, 0, RESTORE, RETURN, 0],
    ] {
        assert!(!allowed(&words), "{words:08x?}");
    }
    assert!(!allowed(&[
        ALLOC, SAVE, JAL, FREE, ALLOC, RESTORE, RETURN, FREE
    ]));
    // OR s0,ra,zero. Preserve s0 across the call to isolate the JR timing.
    let saved = [G(R::S0)];
    let leaf = Function::external(
        0x2000,
        Contract {
            preserves: &saved,
            ..Contract::default()
        },
    );
    for (suffix, ok) in [
        ([0x0200_f825, RETURN, 0], true),
        ([0, RETURN, 0x0200_f825], false),
    ] {
        let body = code(
            0x1000,
            &[0x03e0_8025, JAL, 0, suffix[0], suffix[1], suffix[2]],
        );
        assert_eq!(
            verify_allegrex(&[function(&body), leaf.clone()], 16, |_| false).is_ok(),
            ok
        );
    }
    // Frame is already empty. Changing RA in the slot cannot redirect JR.
    assert!(allowed(&[RETURN, 0x341f_0001]));
    assert!(!allowed(&[0x341f_0001, RETURN, 0]));
    // A VFPU prefix, CACHE and SC are outside this integer convention.
    for instruction in [0xdc00_00e4, 0xbc04_0000, 0xe3a0_0000] {
        let ops = code(0x1000, &[instruction, RETURN, 0]);
        assert!(verify_allegrex(&[function(&ops)], 4, |_| true).is_err());
    }
}
#[test]
fn both_slots_contribute_to_nested_depth_and_preserved_values() {
    // Save S0 in the outer frame. S0 is volatile in the callee.
    let outer = code(
        0x1000,
        &[
            ALLOC,
            SAVE | 12,
            0xafb0_0008,
            JAL,
            0,
            0x8fb0_0008,
            RESTORE | 12,
            RETURN,
            FREE,
        ],
    );
    let inner = code(0x2000, &[ALLOC, 0x3410_0001, RETURN, FREE]);
    let saved = [G(R::S0)];
    let items = [
        Function::new(0x2000, &inner, Contract::default()),
        Function::new(
            0x1000,
            &outer,
            Contract {
                preserves: &saved,
                ..Contract::default()
            },
        ),
    ];
    let proof = verify_allegrex(&items, 16, |_| false).unwrap();
    assert_eq!(proof.stack(0x1000).unwrap().bound(), Some(32));
    assert_eq!(
        proof.calls(0x1000).unwrap(),
        &[Call {
            site: 0x100c,
            target: 0x2000,
            depth: 16
        }]
    );
    let bad = code(
        0x1000,
        &[
            ALLOC,
            SAVE | 12,
            0xafb0_0008,
            JAL,
            0,
            0x8fb0_0004,
            RESTORE | 12,
            RETURN,
            FREE,
        ],
    );
    let changed = Function::new(
        0x1000,
        &bad,
        Contract {
            preserves: &saved,
            ..Contract::default()
        },
    );
    assert!(verify_allegrex(&[items[0].clone(), changed], 16, |_| false).is_err());
}

#[test]
fn jalr_rejects_a_slot_write_to_its_source_even_if_the_target_was_sampled() {
    use program_analysis::calls::Error;
    use typed_isa_core::{FlowError, PathError, SequenceError};
    // Sony ALLEGREX p. 45. ORI t0,$2000 / JALR ra,t0 / ORI t0,$3000.
    let body = code(
        0x1000,
        &[
            ALLOC,
            SAVE,
            0x3408_2000,
            0x0100_f809,
            0x3408_3000,
            RESTORE,
            RETURN,
            FREE,
        ],
    );
    let calls = [(0x100c, 0x2000)];
    let f = function(&body).with_indirect_calls(&calls);
    let result = verify_allegrex(&[f, ext()], 16, |_| false);
    assert!(
        matches!(
            result,
            Err(Error::Path {
                entry: 0x1000,
                source: PathError::Flow(FlowError::Semantics(SequenceError::Semantics {
                    index: 4,
                    source: allegrex::SemanticError::DelaySlotWrite { register },
                })),
            }) if register.index() == 8
        ),
        "{result:?}"
    );
}

#[test]
fn jalr_requires_the_declared_target_with_an_unrelated_slot_write() {
    // Preserve t0 in the slot. The address placed in t1 is not the target.
    let body = code(
        0x1000,
        &[
            ALLOC,
            SAVE,
            0x3408_2000,
            0x0100_f809,
            0x3409_3000,
            RESTORE,
            RETURN,
            FREE,
        ],
    );
    for target in [0x2000, 0x3000] {
        let calls = [(0x100c, target)];
        let f = function(&body).with_indirect_calls(&calls);
        let result = verify_allegrex(
            &[f, ext(), Function::external(0x3000, Contract::default())],
            16,
            |_| false,
        );
        assert_eq!(result.is_ok(), target == 0x2000, "{result:?}");
    }
    assert!(verify_allegrex(&[function(&body), ext()], 16, |_| false).is_err());
}

#[test]
fn regions_observe_the_link_after_the_slot_under_the_same_rules() {
    let body = code(0x1000, &[JAL, ALLOC, FREE]);
    let callee = code(0x2000, &[RETURN, 0]);
    let region = Region {
        entry: 0x1000,
        code: &body,
        continuation: 0x100c,
    };
    let def = Function::new(0x2000, &callee, Contract::default());
    let proof = verify_allegrex_region(region, &[def], 16, &[], |_| false).unwrap();
    assert_eq!(proof.graph.calls(0x1000).unwrap()[0].depth, 16);
}

#[test]
fn lw_word_and_literal_values_are_available_without_an_extra_psx_delay() {
    use program_analysis::{
        RegisterValue,
        calls::{Origin, Permit, WordContract, verify_allegrex_with_words},
    };
    // LW v0,$400(zero) / JR ra / SW a0,$400(zero).
    for (slot, ok) in [
        (0xac04_0400, true),
        (0xac05_0400, false),
        (0xac04_0404, false),
        (0xa004_0400, false),
    ] {
        let body = code(0x1000, &[0x8c02_0400, RETURN, slot]);
        let f = function(&body).with_words(WordContract {
            writes: &[(0x400, Origin::Register(G(R::A0)))],
            returns: &[(G(R::V0), 0x400)],
            ..WordContract::default()
        });
        let result = verify_allegrex_with_words(&[f], 16, &[], &[0x400], |_| Permit::Word(0x400));
        assert_eq!(result.is_ok(), ok, "{slot:x} {result:?}");
        if let Ok(proof) = result {
            proof
                .graph
                .verify_word_writes(
                    0x1000,
                    &[program_analysis::calls::word_writes::WordWrite {
                        entry: 0x1000,
                        site: 0x1008,
                        address: 0x400,
                    }],
                )
                .unwrap();
        }
    }
    // LW t0,$400(zero) / ADDIU v0,t0,1 / JR ra / NOP.
    let body = code(0x1000, &[0x8c08_0400, 0x2502_0001, RETURN, 0]);
    let expected = [(G(R::V0), RegisterValue::Constant(0x1020_3041))];
    for literal in [0x1020_3040u32.to_le_bytes(), 0x1020_3040u32.to_be_bytes()] {
        let f = Function::new(
            0x1000,
            &body,
            Contract {
                returns: &expected,
                ..Contract::default()
            },
        );
        assert_eq!(
            verify_allegrex_with_words(&[f], 16, &[(0x400, literal)], &[], |_| Permit::Reject)
                .is_ok(),
            literal[0] == 0x40
        );
    }
}

// MIPS32 Vol II, LW / BEQ / JALR. Check a word immediately, test the
// loaded register on both operand sides, then supply the callback argument
// in the call slot. The callback itself remains an external assumption.
#[test]
fn a_guarded_callback_requires_the_tested_nonzero_word_and_slot_contract() {
    use program_analysis::calls::{Callback, Origin, Permit, verify_allegrex_with_words};
    const SITE: u32 = 0x1014;
    const LOAD: u32 = 0x8c08_0400; // LW t0,$400(zero)
    const CHECK: u32 = 0x1100_0003; // BEQ t0,zero,$101c
    const CALL: u32 = 0x0100_f809; // JALR ra,t0
    const ARG: u32 = 0x2404_0007; // ADDIU a0,zero,7
    const INPUT: L = G(R::A0);
    let check = |load, branch, guard_slot, call, call_slot| {
        let body = code(
            0x1000,
            &[
                ALLOC,
                SAVE | 12,
                load,
                branch,
                guard_slot,
                call,
                call_slot,
                RESTORE | 12,
                RETURN,
                FREE,
            ],
        );
        let callbacks = [Callback {
            site: SITE,
            word: 0x400,
            contract: Contract {
                requires: &[(INPUT, 7..=7)],
                stack_arguments: 8,
                ..Default::default()
            },
            preserves: &[],
        }];
        verify_allegrex_with_words(
            &[function(&body).with_callbacks(&callbacks)],
            16,
            &[],
            &[0x400, 0x404],
            |_| Permit::Reject,
        )
    };
    for branch in [CHECK, 0x1008_0003] {
        let proof = check(LOAD, branch, 0, CALL, ARG).unwrap();
        assert_eq!(proof.graph.calls(0x1000).unwrap(), &[]);
        assert_eq!(proof.graph.stack(0x1000).unwrap().bound(), None);
        let edges = proof.graph.callbacks(0x1000).unwrap();
        assert_eq!(edges.len(), 1);
        assert_eq!(
            (edges[0].site, edges[0].word, edges[0].depth),
            (SITE, 0x400, 16)
        );
        assert_eq!(
            proof.inputs(SITE).unwrap().origin(&INPUT),
            Some(Origin::Constant(7))
        );
    }
    for (load, branch, slot, call, arg) in [
        (LOAD | 4, CHECK, 0, CALL, ARG),       // loaded the other word
        (LOAD, 0x1120_0003, 0, CALL, ARG),     // BEQ t1,zero
        (LOAD, 0x1500_0003, 0, CALL, ARG),     // BNE t0,zero
        (LOAD, 0x1100_0001, 0, CALL, ARG),     // target equals fallthrough
        (LOAD, 0x5100_0003, 0, CALL, ARG),     // BEQL requires a different slot rule
        (LOAD, CHECK, 0x3408_0000, CALL, ARG), // clear t0 in the guard slot
        (LOAD, CHECK, 0, 0x0120_f809, ARG),    // JALR ra,t1
        (LOAD, CHECK, 0, CALL, ARG - 1),       // wrong argument
    ] {
        assert!(
            check(load, branch, slot, call, arg).is_err(),
            "{load:x} {branch:x} {slot:x} {call:x} {arg:x}"
        );
    }
}

#[test]
fn a_merge_store_cannot_be_declared_disjoint_from_its_containing_word() {
    use program_analysis::calls::{Permit, verify_allegrex_with_words};
    // SWL and SWR only select bytes in the containing aligned word.
    for op in [0xa800_0000, 0xb800_0000] {
        for offset in 0x3fc..0x408 {
            let ops = code(0x1000, &[RETURN, op | offset]);
            let proof = verify_allegrex_with_words(&[function(&ops)], 16, &[], &[0x400], |_| {
                Permit::Disjoint
            });
            assert_eq!(
                proof.is_ok(),
                offset & !3 != 0x400,
                "{op:x} {offset:x} {proof:?}"
            );
        }
    }
}
