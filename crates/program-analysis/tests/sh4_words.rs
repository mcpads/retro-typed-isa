//! Renesas SH-4 Software Manual, REJ09B0318-0600, pp. 331–334 and
//! 342–343 (MOV.L), §§9.5–6, 9.9, 9.11–12, 9.49 and 9.101 (BF,
//! BF/S, BSR, BT, BT/S, JSR and TST).
//! <https://www.renesas.com/en/document/mas/sh-4-software-manual>
//! Start with placed instruction words and independently specified effects.
use program_analysis::calls::word_writes::{WordWrite, WriteError};
use program_analysis::{ReadyError, calls::*};
use sh4::{
    FpscrState, FpuPrecision, FpuTransferSize, GeneralRegisterLocation as G, Instruction as I,
    Location as L, Register as R, decode_word,
};
use typed_isa_core::{FlowError, PathError};

const MODE: FpscrState = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);
const WORD: u32 = 0x8c00_003c;
const RTS: u16 = 0x000b;
const NOP: u16 = 0x0009;
const fn reg(r: R) -> L {
    L::General(G::Primary(r))
}
type Check = Result<WordProof<L>, Error<sh4::SemanticError, L>>;

fn body(entry: u32, raw: &[u16], mode: FpscrState) -> Vec<(u32, I)> {
    raw.iter()
        .enumerate()
        .map(|(i, &op)| (entry + i as u32 * 2, decode_word(op, mode).unwrap()))
        .collect()
}

fn violation(result: Check) -> Violation<L> {
    match result.unwrap_err() {
        Error::Path {
            source: PathError::Rejected(_, ReadyError::Policy(v)),
            ..
        } => v,
        e => panic!("{e}"),
    }
}

#[test]
fn cache_writes_need_individual_grants_and_cannot_bypass_stack_checks() {
    use sh4::Addressing::{CacheBlock, EvictedCacheBlock, StoreQueueDestination};
    let run = |raw: &[u16], deny, permit| {
        let ops = body(0x100, raw, MODE);
        let f = Function::new(0x100, &ops, Contract::default());
        verify_sh4_with_words(&[f], MODE, 4, &[], &[WORD], |s| {
            let L::Memory(m) = *s.location else {
                panic!("expected a memory store")
            };
            assert_eq!(m.byte_len, 32);
            if Some(m.addressing) == deny {
                Permit::Reject
            } else {
                permit
            }
        })
    };
    // §4.3.2 and §4.6.3. Refuse each possible PREF write in turn.
    // OCBP and OCBWB can write the requested block. OCBI discards it.
    let r4 = G::Primary(R::R4);
    for (slot, target) in [
        (0x0483, EvictedCacheBlock(r4)),
        (0x0483, StoreQueueDestination(r4)),
        (0x04a3, CacheBlock(r4)),
        (0x04b3, CacheBlock(r4)),
    ] {
        let code = [RTS, slot];
        run(&code, None, Permit::Disjoint).unwrap();
        assert!(
            matches!(violation(run(&code, Some(target), Permit::Disjoint)),
            Violation::Store(L::Memory(m)) if m.addressing == target)
        );
        assert!(matches!(
            violation(run(&code, None, Permit::Word(WORD))),
            Violation::Store(_)
        ));
        // Select R15 directly or copy it to R4 with MOV R15,R4.
        for raw in [&[RTS, slot | 0x0f00][..], &[0x64f3, RTS, slot]] {
            assert!(matches!(
                violation(run(raw, None, Permit::Disjoint)),
                Violation::Stack(0)
            ));
        }
    }
    run(&[RTS, 0x0493], None, Permit::Reject).unwrap();
}

#[test]
fn exchange_returns_the_incoming_word_and_publishes_the_entry_register_in_the_slot() {
    // MOV.L <ea>,R2; RTS; MOV.L R4,<ea>. The displacement range is
    // 0..15 longwords. The implicit index R0 instead counts bytes.
    for (load, store, base, index) in [
        (0x6232, 0x2342, WORD, 12),
        (0x523f, 0x134f, 0x8c00_0000, 12),
        (0x023e, 0x0346, 0x8c00_0030, 12),
    ] {
        for precision in [FpuPrecision::Single, FpuPrecision::Double] {
            for size in [FpuTransferSize::Single, FpuTransferSize::Pair] {
                let mode = FpscrState::new(precision, size);
                let code = body(0, &[load, RTS, store], mode);
                let args = [(reg(R::R3), base..=base), (reg(R::R0), index..=index)];
                let contract = Contract {
                    requires: &args,
                    ..Default::default()
                };
                let source = Origin::Register(reg(R::R4));
                let writes = [(WORD, source)];
                let returns = [(reg(R::R2), WORD)];
                let f = Function::new(0, &code, contract).with_words(WordContract {
                    returns: &returns,
                    writes: &writes,
                    ..Default::default()
                });
                let proof =
                    verify_sh4_with_words(&[f], mode, 4, &[], &[WORD], |_| Permit::Word(WORD))
                        .unwrap();
                assert_eq!(
                    proof.store(4),
                    Some(&WordStore {
                        address: WORD,
                        source: Some(source)
                    })
                );
                assert!(proof.store(0).is_none());
            }
        }
    }
}

#[test]
fn unsigned_literals_remain_distinct_from_writable_storage() {
    // MOV.L @(2,PC),R4 at PC=0 reads the pool at 4+2*4.
    let code = body(0, &[0xd402, RTS, 0x2342], MODE);
    let run = |pool: &[(u32, [u8; 4])]| {
        let args = [(reg(R::R3), WORD..=WORD)];
        let f = Function::new(
            0,
            &code,
            Contract {
                requires: &args,
                ..Default::default()
            },
        )
        .with_words(WordContract {
            writes: &[(WORD, Origin::Constant(0xfedc_ba98))],
            ..Default::default()
        });
        verify_sh4_with_words(&[f], MODE, 4, pool, &[WORD], |_| Permit::Word(WORD))
    };
    let literal = (12, [0x98, 0xba, 0xdc, 0xfe]);
    assert_eq!(
        run(&[literal]).unwrap().store(4).unwrap().source,
        Some(Origin::Constant(0xfedc_ba98))
    );
    assert!(matches!(
        violation(run(&[(12, [0xfe, 0xdc, 0xba, 0x98])])),
        Violation::Word(WORD)
    ));
    assert!(run(&[literal, (WORD, [0; 4])]).is_err());
}

#[test]
fn indexed_load_reads_the_old_index_even_if_it_is_also_the_destination() {
    // MOV.L @(R0,R3),R0. The address uses R0 before the memory read.
    let code = body(0, &[0x003e, RTS, NOP], MODE);
    let run = |index| {
        let args = [
            (reg(R::R3), 0x8c00_0030..=0x8c00_0030),
            (reg(R::R0), index..=index),
        ];
        let returns = [(reg(R::R0), WORD)];
        let f = Function::new(
            0,
            &code,
            Contract {
                requires: &args,
                ..Default::default()
            },
        )
        .with_words(WordContract {
            returns: &returns,
            ..Default::default()
        });
        verify_sh4_with_words(&[f], MODE, 4, &[], &[WORD], |_| Permit::Reject)
    };
    run(12)
        .unwrap()
        .graph
        .verify_words_untouched(0, &[WORD])
        .unwrap();
    assert!(matches!(violation(run(8)), Violation::Result(r) if r == reg(R::R0)));
}

#[test]
fn a_checked_callee_must_restore_the_original_bits_even_in_a_return_slot() {
    // Save PR; BSR 0x20; MOV #-1,R4; restore PR; RTS; NOP.
    let caller = body(0, &[0x4f22, 0xb00d, 0xe4ff, 0x4f26, RTS, NOP], MODE);
    let run = |slot| {
        let callee = body(0x20, &[0x6232, 0x2342, RTS, slot], MODE);
        let args = [(reg(R::R3), WORD..=WORD)];
        let contract = Contract {
            requires: &args,
            ..Default::default()
        };
        let kept = WordContract {
            preserves: &[WORD],
            ..Default::default()
        };
        verify_sh4_with_words(
            &[
                Function::new(0, &caller, contract).with_words(kept),
                Function::new(0x20, &callee, contract).with_words(kept),
            ],
            MODE,
            4,
            &[],
            &[WORD],
            |_| Permit::Word(WORD),
        )
    };
    let proof = run(0x2322).unwrap(); // MOV.L R2,@R3
    assert_eq!(
        proof.inputs(2).unwrap().origin(&reg(R::R4)),
        Some(Origin::Constant(u32::MAX))
    );
    assert_eq!(
        proof.store(0x22).unwrap().source,
        Some(Origin::Register(reg(R::R4)))
    );
    assert_eq!(proof.store(0x26).unwrap().source, Some(Origin::Word(WORD)));
    let writes = [0x22, 0x26].map(|site| WordWrite {
        entry: 0x20,
        site,
        address: WORD,
    });
    assert_eq!(proof.graph.word_writes(0).unwrap(), writes);
    assert_eq!(
        proof.graph.verify_words_untouched(0, &[WORD]),
        Err(WriteError::Written(writes[0]))
    );
    assert!(matches!(violation(run(NOP)), Violation::Word(WORD)));
    assert!(matches!(violation(run(0x2342)), Violation::Word(WORD)));
}

#[test]
fn a_known_overlap_cannot_be_approved_as_disjoint_or_as_a_partial_word() {
    let run = |mode, store, base, permit| {
        let code = body(0, &[RTS, store], mode);
        let args = [(reg(R::R3), base)];
        let f = Function::new(
            0,
            &code,
            Contract {
                requires: &args,
                ..Default::default()
            },
        );
        verify_sh4_with_words(&[f], mode, 4, &[], &[WORD, WORD + 4], |_| permit)
    };
    let word = Permit::Word(WORD);
    for permit in [Permit::Reject, Permit::Disjoint, Permit::Word(WORD + 4)] {
        assert!(matches!(
            violation(run(MODE, 0x2342, WORD..=WORD, permit)),
            Violation::Store(_)
        ));
    }
    // Even with the exact resulting address, @-R3 is not a plain store.
    assert!(matches!(
        violation(run(MODE, 0x2346, WORD + 4..=WORD + 4, word)),
        Violation::Store(_)
    ));
    // MOV.B, MOV.W and FMOV.S. Even the four-byte float store is
    // outside the general-register exchange rule.
    let pair = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Pair);
    for (mode, store) in [
        (MODE, 0x2340),
        (MODE, 0x2341),
        (MODE, 0xf34a),
        (pair, 0xf34a),
    ] {
        for permit in [word, Permit::Disjoint] {
            assert!(matches!(
                violation(run(mode, store, WORD..=WORD, permit)),
                Violation::Store(_)
            ));
        }
    }
    // Same bits and aligned address. Only SZ=1 reaches the tracked word.
    let preceding = WORD - 4..=WORD - 4;
    run(MODE, 0xf34a, preceding.clone(), Permit::Disjoint).unwrap();
    assert!(matches!(
        violation(run(pair, 0xf34a, preceding, Permit::Disjoint)),
        Violation::Store(_)
    ));
    for base in [WORD + 1..=WORD + 1, WORD..=WORD + 4] {
        assert!(matches!(
            violation(run(MODE, 0x2342, base, word)),
            Violation::Store(_)
        ));
    }
    assert!(matches!(
        violation(run(MODE, 0x2542, WORD..=WORD, word)),
        Violation::Store(_)
    ));
}

#[test]
fn guarded_jsr_requires_the_nonzero_arm_and_checks_arguments_after_its_slot() {
    // Save PR; MOV.L @R3,R2; TST R2,R2; BT/S 14; NOP; JSR @R2;
    // MOV #7,R2; restore PR; RTS; NOP. JSR consumes R2 before the slot.
    let raw = [
        0x4f22, 0x6232, 0x2228, 0x8d02, NOP, 0x420b, 0xe207, 0x4f26, RTS, NOP,
    ];
    let run = |ops: &[u16]| {
        let code = body(0, ops, MODE);
        let args = [(reg(R::R3), WORD..=WORD)];
        let required = [(reg(R::R2), 7..=7)];
        let callbacks = [Callback {
            site: 10,
            word: WORD,
            contract: Contract {
                requires: &required,
                ..Default::default()
            },
            preserves: &[WORD],
        }];
        let f = Function::new(
            0,
            &code,
            Contract {
                requires: &args,
                ..Default::default()
            },
        )
        .with_callbacks(&callbacks)
        .with_words(WordContract {
            preserves: &[WORD],
            ..Default::default()
        });
        verify_sh4_with_words(&[f], MODE, 4, &[], &[WORD], |_| Permit::Word(WORD))
    };
    let proof = run(&raw).unwrap();
    assert_eq!(
        proof.inputs(10).unwrap().origin(&reg(R::R2)),
        Some(Origin::Constant(7))
    );
    assert_eq!(
        proof.graph.callbacks(0).unwrap(),
        &[CallbackCall {
            site: 10,
            word: WORD,
            depth: 4
        }]
    );
    assert_eq!(proof.graph.stack(0).unwrap().bound(), None);
    assert!(matches!(
        proof.graph.word_writes(0),
        Err(WriteError::Open(limits::Boundary::Callback {
            caller: 0,
            site: 10,
            word: WORD
        }))
    ));
    let change = |i, op| {
        let mut changed = raw;
        changed[i] = op;
        run(&changed)
    };
    change(3, 0x8902).unwrap(); // BT 14, no slot
    change(4, 0x0008).unwrap(); // CLRT after BT/S sampled T
    let mut stale = raw;
    stale[3] = 0x0008; // CLRT before BT destroys the test
    stale[4] = 0x8901;
    assert!(matches!(violation(run(&stale)), Violation::Callback(10)));
    for (i, op) in [
        (1, 0x6231), // MOV.W sign-extends a halfword
        (1, 0x6236), // MOV.L @R3+,R2 is outside this load policy
        (2, 0x2238), // TST R3,R2
        (2, 0x2338), // TST R3,R3
        (3, 0x8f02), // BF/S
        (3, 0x8d00), // both arms reach the JSR
        (3, 0x8900), // zero jumps directly to the JSR, bypassing NOP
        (4, 0xe201), // clobber R2 in the branch slot
        (4, 0x2342), // replace the pointer in that slot
        (5, 0x430b), // call R3
    ] {
        assert!(
            matches!(violation(change(i, op)), Violation::Callback(10)),
            "{op:04x}"
        );
    }
    for op in [0xf3fd, 0xfbfd] {
        // The two paths to the PR restore must agree on SZ and FR.
        // FSCHG or FRCHG in the JSR slot changes only the nonzero path.
        assert!(matches!(
            change(6, op),
            Err(Error::Path {
                source: PathError::Flow(FlowError::ConflictingEntry(7)),
                ..
            })
        ));
    }
    assert!(matches!(
        violation(change(6, 0xe206)),
        Violation::CallbackArgument(10, _)
    ));
}

// §§4.3, 9.61, 9.99. Raw scalar stores are the controls for both the
// permission check and the physical alias windows. Only the two explicit
// cache operations can return a dirty line under this profile.
#[test]
fn scalar_permission_and_placement_do_not_cover_a_cache_return() {
    use program_analysis::{
        ByteSpan,
        calls::{aliases::AliasError, storage::StackPlacement},
        memory::StorageWindow,
    };
    const ENTRY: u32 = 0xac00_0110;
    let windows = [0x8c00_0000, 0xac00_0000].map(|start| StorageWindow {
        logical: ByteSpan::new(start, 0x0100_0000).unwrap(),
        space: 0,
        offset: 0,
    });
    for (op, control, address, width, protected) in [
        (0x441b, 0x2400, 0x8c00_001f, 1, 0xac00_0000),
        (0x04c3, 0x2402, 0x8c00_001c, 4, 0xac00_4000),
    ] {
        let run = |word, deny| {
            let ops = body(ENTRY, &[word, RTS, NOP], MODE);
            let requires = [(reg(R::R4), address..=address)];
            let f = Function::new(
                ENTRY,
                &ops,
                Contract {
                    requires: &requires,
                    ..Default::default()
                },
            );
            verify_sh4_with_words(&[f], MODE, 4, &[], &[], |s| match *s.location {
                L::Memory(m) if m.byte_len == deny => Permit::Reject,
                L::Memory(_) => Permit::Disjoint,
                _ => panic!("unexpected store"),
            })
        };
        for deny in [width, 32] {
            assert!(matches!(
                violation(run(op, deny)),
                Violation::Store(L::Memory(m)) if m.byte_len == deny
            ));
        }
        let place = StackPlacement {
            sp: 0x8c00_8000,
            allocation: ByteSpan::ALL,
            windows: &windows,
            protected: &[ByteSpan::new(protected, 1).unwrap()],
        };
        let plain = run(control, 32).unwrap().graph;
        assert_eq!(
            plain
                .verify_store_aliases(ENTRY, 0, place)
                .unwrap()
                .stores
                .len(),
            1
        );
        let alias = [ByteSpan::new(address | 0x2000_0000, 1).unwrap()];
        assert!(matches!(
            plain.verify_store_aliases(
                ENTRY,
                0,
                StackPlacement {
                    protected: &alias,
                    ..place
                }
            ),
            Err(AliasError::Alias { site: ENTRY, .. })
        ));
        let cached = run(op, 0).unwrap().graph;
        assert!(matches!(
            cached.verify_store_aliases(ENTRY, 0, place),
            Err(AliasError::Unresolved { site: ENTRY, .. })
        ));
    }
}
