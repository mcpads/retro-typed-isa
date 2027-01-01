//! The oracle is byte identity (space, offset), including both endpoints.
//! IDT R30xx Software Reference Manual, Appendix A, SW, SWL, SWR, JAL and
//! JR. The little-endian left store writes through the selected byte, the
//! right store from it. Delay-slot stores execute before control transfers.
#![cfg(feature = "psx-r3000a-core")]
use program_analysis::{
    ByteSpan,
    calls::{
        Callback, Contract, Function, Permit, Proof,
        aliases::{AliasError as E, StoreSpan},
        limits::Boundary,
        storage::{PlacementError, StackPlacement, StackTarget as Target},
        verify_psx, verify_psx_with_words,
        word_writes::{WordWrite, WriteError},
    },
    memory::StorageWindow,
};
use psx_r3000a::{Instruction, Location::Gpr, Register, decode_word};

const ROOT: u32 = 0x100;
const JR: u32 = 0x03e0_0008;
const SW: u32 = 0xac00_1700;
const WORD: u32 = 0x700;

fn code<const N: usize>(entry: u32, words: [u32; N]) -> [(u32, Instruction); N] {
    std::array::from_fn(|i| {
        let at = entry + 4 * i as u32;
        (at, decode_word(words[i], at).unwrap())
    })
}

fn bytes(first: u32, width: u32) -> ByteSpan {
    ByteSpan::new(first, width).unwrap()
}

fn window(first: u32, width: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: bytes(first, width),
        space: 0,
        offset,
    }
}

fn mirror(offset: u32) -> [StorageWindow; 3] {
    [
        window(0, 0x1700, 0),
        window(0x1700, 8, offset),
        window(0x1708, 0xe8f8, 0x1708),
    ]
}

fn place(windows: &[StorageWindow]) -> StackPlacement<'_> {
    StackPlacement {
        sp: 0x2000,
        allocation: ByteSpan::ALL,
        windows,
        protected: &[],
    }
}

fn leaf(op: u32, permit: Permit) -> Proof {
    let body = code(ROOT, [JR, op]);
    verify_psx_with_words(
        &[Function::new(ROOT, &body, Contract::default())],
        8,
        &[(0x600, [0; 4])],
        &[0x500, WORD],
        |_| permit,
    )
    .unwrap()
    .graph
}

#[test]
fn a_reused_return_slot_store_must_be_safe_for_each_caller_and_its_pool() {
    use program_analysis::ReadyError;
    use program_analysis::calls::{Error, RegionExit, VerifiedCallees, Violation};
    use typed_isa_core::PathError;
    let leaf = code(ROOT, [JR, SW]);
    let f = Function::new(ROOT, &leaf, Contract::default());
    let verified = VerifiedCallees::<psx_r3000a::PsxR3000A>::verify(&[f], 8, &[], |s| {
        s.entry == ROOT && s.pc == ROOT + 4
    })
    .unwrap();
    let caller = code(0x80, [0x0c00_0040, 0]); // JAL 0x100, NOP
    let check = |grant: bool, pool: &[(u32, [u8; 4])]| {
        verified.verify_region(
            Function::new(0x80, &caller, Contract::default()),
            RegionExit::Call {
                site: 0x80,
                resume: 0x88,
            },
            pool,
            |s| grant && s.entry == ROOT && s.pc == ROOT + 4,
        )
    };
    // Denying the old store and protecting its destination via
    // a new literal both require another decision at the original site.
    for res in [check(false, &[]), check(true, &[(0x1700, [0; 4])])] {
        assert!(matches!(
            res,
            Err(Error::Path {
                entry: ROOT,
                source: PathError::Rejected(1, ReadyError::Policy(Violation::Store(_)))
            })
        ));
    }
    // At a different placement that same store targets the caller
    // slot directly. No physical map is needed for this contradiction.
    let intersecting = code(0x16fc, [0x0c00_0040, 0]);
    let conflict = verified.verify_region(
        Function::new(0x16fc, &intersecting, Contract::default()),
        RegionExit::Call {
            site: 0x16fc,
            resume: 0x1704,
        },
        &[],
        |_| true,
    );
    assert!(
        matches!(conflict, Err(Error::Inventory(0x1700))),
        "{conflict:?}"
    );
    let proof = check(true, &[(0x600, [0; 4])]).unwrap();
    let verify = |offset| {
        proof
            .graph
            .verify_store_aliases(0x80, 0, place(&mirror(offset)))
    };
    assert_eq!(
        verify(0x1700).unwrap().stores,
        [StoreSpan {
            entry: ROOT,
            site: 0x104,
            bytes: bytes(0x1700, 4),
            word: None,
        }]
    );
    for (offset, other, target) in [
        (0x84, 0x84, Target::Instruction(0x84)),
        (0x5fd, 0x600, Target::Literal(0x600)),
    ] {
        assert_eq!(
            verify(offset),
            Err(E::Alias {
                entry: ROOT,
                site: 0x104,
                address: 0x1700 + other - offset,
                other,
                target,
            })
        );
    }
}

#[test]
fn every_byte_of_code_pool_and_words_uses_physical_identity() {
    let proof = leaf(SW, Permit::Disjoint);
    proof.verify_words_untouched(ROOT, &[WORD]).unwrap();
    for (offset, address, other, target) in [
        (0x100, 0x1700, 0x100, Target::Instruction(ROOT)),
        (0x107, 0x1700, 0x107, Target::Instruction(0x104)),
        (0x5fd, 0x1703, 0x600, Target::Literal(0x600)),
        (0x500, 0x1700, 0x500, Target::Word(0x500)),
        (0x6fd, 0x1703, WORD, Target::Word(WORD)),
        (0x700, 0x1700, WORD, Target::Word(WORD)),
        (0x703, 0x1700, 0x703, Target::Word(WORD)),
    ] {
        let windows = mirror(offset);
        // Original placement accepts this map under the store assumption.
        proof
            .verify_stack_storage(ROOT, 0, &[], place(&windows))
            .unwrap();
        assert_eq!(
            proof.verify_words_untouched_mapped(ROOT, &[WORD], 0, place(&windows)),
            Err(E::Alias {
                entry: ROOT,
                site: 0x104,
                address,
                other,
                target
            })
        );
    }
    for (offset, space) in [(0x6fc, 0), (0x704, 0), (0x1700, 0), (0x700, 1)] {
        let mut windows = mirror(offset);
        windows[1].space = space;
        let checked = proof
            .verify_words_untouched_mapped(ROOT, &[WORD], 0, place(&windows))
            .unwrap();
        assert_eq!(
            checked.stores,
            [StoreSpan {
                entry: ROOT,
                site: 0x104,
                bytes: bytes(0x1700, 4),
                word: None,
            }]
        );
    }
}

#[test]
fn a_word_permit_cannot_override_additional_protection_or_no_write() {
    let proof = leaf(0xac00_0500, Permit::Word(0x500));
    let windows = mirror(0x500);
    let checked = proof
        .verify_words_untouched_mapped(ROOT, &[WORD], 0, place(&windows))
        .unwrap();
    assert_eq!(checked.stores[0].word, Some(0x500));
    assert_eq!(checked.stores[0].bytes, bytes(0x500, 4));
    assert_eq!(
        proof.verify_words_untouched_mapped(ROOT, &[0x500], 0, place(&windows)),
        Err(E::Words(WriteError::Written(WordWrite {
            entry: ROOT,
            site: 0x104,
            address: 0x500
        })))
    );
    for protected in [bytes(0x503, 1), bytes(0x1703, 1)] {
        assert_eq!(
            proof.verify_store_aliases(
                ROOT,
                0,
                StackPlacement {
                    protected: &[protected],
                    ..place(&windows)
                }
            ),
            Err(E::Alias {
                entry: ROOT,
                site: 0x104,
                address: 0x503,
                other: protected.first(),
                target: Target::Protected(0)
            })
        );
    }
}

#[test]
fn signed_displacement_can_select_the_final_cpu_byte() {
    let proof = leaf(0xac00_fffc, Permit::Disjoint); // SW zero,-4(zero)
    let windows = [StorageWindow {
        logical: ByteSpan::ALL,
        space: 0,
        offset: 0,
    }];
    let checked = proof
        .verify_store_aliases(ROOT, 0, place(&windows))
        .unwrap();
    assert_eq!(checked.stores[0].bytes, bytes(u32::MAX - 3, 4));
    let end = StackPlacement {
        protected: &[bytes(u32::MAX, 1)],
        ..place(&windows)
    };
    assert!(matches!(
        proof.verify_store_aliases(ROOT, 0, end),
        Err(E::Alias {
            address: u32::MAX,
            other: u32::MAX,
            target: Target::Protected(0),
            ..
        })
    ));
}

#[test]
fn split_writes_need_every_byte_but_do_not_reserve_each_other() {
    let body = code(ROOT, [SW, JR, SW]);
    let proof = verify_psx(
        &[Function::new(ROOT, &body, Contract::default())],
        8,
        |_| true,
    )
    .unwrap();
    let mut windows = [
        window(0, 0x1700, 0),
        window(0x1700, 2, 0x800),
        window(0x1702, 2, 0x800),
    ];
    assert_eq!(
        proof.verify_store_aliases(ROOT, 0, place(&windows[..2])),
        Err(E::Unmapped {
            entry: ROOT,
            site: ROOT,
            address: 0x1702
        })
    );
    let checked = proof
        .verify_store_aliases(ROOT, 0, place(&windows))
        .unwrap();
    assert_eq!(checked.stores.len(), 2);
    assert_eq!(
        proof.verify_words_untouched_mapped(ROOT, &[], 0, place(&windows)),
        Err(E::Words(WriteError::NoTracking))
    );
    // A nested protected interval must not hide the end of an earlier one.
    let protected = [bytes(0x700, 0x101), bytes(0x780, 2)];
    assert_eq!(
        proof.verify_store_aliases(
            ROOT,
            0,
            StackPlacement {
                protected: &protected,
                ..place(&windows)
            }
        ),
        Err(E::Alias {
            entry: ROOT,
            site: ROOT,
            address: 0x1700,
            other: 0x800,
            target: Target::Protected(0)
        })
    );
    windows[2].offset = 0xff;
    assert_eq!(
        proof.verify_store_aliases(ROOT, 0, place(&windows)),
        Err(E::Alias {
            entry: ROOT,
            site: ROOT,
            address: 0x1703,
            other: ROOT,
            target: Target::Instruction(ROOT)
        })
    );
}

#[test]
fn repeated_calls_and_slots_use_the_same_full_stack_and_inventory() {
    let main = code(
        ROOT,
        [
            0xafb0_0008, // SW s0,8(sp) in the caller's save output
            0x27bd_fff8,
            0xafbf_0004, // reserve eight and save ra
            0x0c00_0080,
            SW, // JAL 200h / SW
            0x0c00_0080,
            0, // JAL 200h / NOP
            0x8fbf_0004,
            0x27bd_0008,
            JR,
            0,
        ],
    );
    let child = code(0x200, [JR, 0xac00_1704]);
    let dead = code(0x300, [JR, 0xac80_0000]); // unresolved SW zero,0(a0)
    let root = Contract {
        stack_arguments: 4,
        saves: &[(8, Gpr(Register::S0))],
        ..Default::default()
    };
    let proof = verify_psx(
        &[
            Function::new(0x300, &dead, Contract::default()),
            Function::new(0x200, &child, Contract::default()),
            Function::new(ROOT, &main, root),
        ],
        8,
        |_| true,
    )
    .unwrap();
    let checked = proof
        .verify_store_aliases(ROOT, 8, place(&mirror(0x1700)))
        .unwrap();
    assert_eq!(checked.stack.private, Some(bytes(0x1ff8, 8)));
    assert_eq!(
        checked.stores,
        [
            StoreSpan {
                entry: ROOT,
                site: 0x110,
                bytes: bytes(0x1700, 4),
                word: None
            },
            StoreSpan {
                entry: 0x200,
                site: 0x204,
                bytes: bytes(0x1704, 4),
                word: None
            },
        ]
    );
    for offset in [0x1ff8, 0x2000, 0x2008] {
        assert_eq!(
            proof.verify_store_aliases(ROOT, 8, place(&mirror(offset))),
            Err(E::Alias {
                entry: ROOT,
                site: 0x110,
                address: 0x1700,
                other: offset,
                target: Target::Stack
            })
        );
    }
    // A detached definition's bytes stay protected, its stores are out of scope.
    assert_eq!(
        proof.verify_store_aliases(ROOT, 8, place(&mirror(0x2fc))),
        Err(E::Alias {
            entry: 0x200,
            site: 0x204,
            address: 0x1704,
            other: 0x300,
            target: Target::Instruction(0x300)
        })
    );
    assert_eq!(
        proof.verify_store_aliases(0x300, 0, place(&mirror(0x1700))),
        Err(E::Unresolved {
            entry: 0x300,
            site: 0x304
        })
    );
    assert!(matches!(
        proof.verify_store_aliases(ROOT, 7, place(&mirror(0x1700))),
        Err(E::Placement(PlacementError::Limit(_)))
    ));
    assert_eq!(
        proof.verify_store_aliases(0x400, 0, place(&[])),
        Err(E::UnknownRoot(0x400))
    );
}

#[test]
fn any_unknown_store_or_open_call_blocks_the_check() {
    let unknown = leaf(0xac80_0000, Permit::Disjoint);
    unknown.verify_words_untouched(ROOT, &[WORD]).unwrap();
    assert_eq!(
        unknown.verify_words_untouched_mapped(ROOT, &[WORD], 0, place(&mirror(0x1700))),
        Err(E::Unresolved {
            entry: ROOT,
            site: 0x104
        })
    );

    let call = code(
        ROOT,
        [
            0x27bd_fff8,
            0xafbf_0004,
            0x0c00_0080,
            0, // save ra / JAL 200h
            0x8fbf_0004,
            0x27bd_0008,
            JR,
            0,
        ],
    );
    let guard = code(
        0x200,
        [
            0x27bd_fff8,
            0xafbf_0004,
            0x8c19_0700,
            0, // LW t9,700h
            0x1320_0003,
            0,
            0x0320_f809,
            0, // BEQ t9,zero,skip / JALR ra,t9
            0x8fbf_0004,
            0x27bd_0008,
            JR,
            0,
        ],
    );
    let callbacks = [Callback {
        site: 0x218,
        word: WORD,
        contract: Contract::default(),
        preserves: &[WORD],
    }];
    for (child, boundary) in [
        (
            Function::external(0x200, Contract::default()),
            Boundary::External(0x200),
        ),
        (
            Function::new(0x200, &guard, Contract::default()).with_callbacks(&callbacks),
            Boundary::Callback {
                caller: 0x200,
                site: 0x218,
                word: WORD,
            },
        ),
    ] {
        let proof = verify_psx_with_words(
            &[Function::new(ROOT, &call, Contract::default()), child],
            8,
            &[],
            &[WORD],
            |_| Permit::Reject,
        )
        .unwrap()
        .graph;
        assert_eq!(
            proof.verify_store_aliases(ROOT, 16, place(&mirror(0x1700))),
            Err(E::Open(boundary))
        );
    }
}

#[test]
fn widened_bases_include_the_last_byte_of_the_last_possible_access() {
    // SW first uses a1 (1700h), then a2 (1704h) on every later pass.
    // The first and second passes both occur for the concrete input a0=2.
    let body = code(
        ROOT,
        [
            0x24a8_0000, // ADDIU t0,a1,0
            0xad00_0000, // SW zero,0(t0)
            0x2484_ffff, // ADDIU a0,a0,-1
            0x1480_fffd, // BNE a0,zero,104h
            0x24c8_0000, // ADDIU t0,a2,0
            JR,
            0,
        ],
    );
    let contract = Contract {
        requires: &[
            (Gpr(Register::A1), 0x1700..=0x1700),
            (Gpr(Register::A2), 0x1704..=0x1704),
        ],
        ..Default::default()
    };
    let proof = verify_psx_with_words(
        &[Function::new(ROOT, &body, contract)],
        8,
        &[],
        &[WORD],
        |_| Permit::Disjoint,
    )
    .unwrap()
    .graph;
    let checked = proof
        .verify_store_aliases(ROOT, 0, place(&mirror(0x1700)))
        .unwrap();
    assert_eq!(
        checked.stores,
        [StoreSpan {
            entry: ROOT,
            site: 0x104,
            bytes: bytes(0x1700, 8),
            word: None
        }]
    );
    assert_eq!(
        proof.verify_store_aliases(ROOT, 0, place(&mirror(0x6f9))),
        Err(E::Alias {
            entry: ROOT,
            site: 0x104,
            address: 0x1707,
            other: WORD,
            target: Target::Word(WORD)
        })
    );
    assert_eq!(
        proof.verify_store_aliases(ROOT, 0, place(&mirror(0x703))),
        Err(E::Alias {
            entry: ROOT,
            site: 0x104,
            address: 0x1700,
            other: 0x703,
            target: Target::Word(WORD)
        })
    );
    let one_unknown = Contract {
        requires: &contract.requires[..1],
        ..contract
    };
    let proof = verify_psx(&[Function::new(ROOT, &body, one_unknown)], 8, |_| true).unwrap();
    assert_eq!(
        proof.verify_store_aliases(ROOT, 0, place(&mirror(0x1700))),
        Err(E::Unresolved {
            entry: ROOT,
            site: 0x104
        })
    );
}

fn check_merge(mut prove: impl FnMut(u32) -> Proof) {
    for (op, first, width, untouched, hit) in [
        (0xa800_1702, 0x1700, 3, 0x1703, 0x1700), // SWL
        (0xb800_1701, 0x1701, 3, 0x1700, 0x1703), // SWR
    ] {
        let proof = prove(op);
        let windows = mirror(0x1700);
        let check = |byte| {
            proof.verify_store_aliases(
                ROOT,
                0,
                StackPlacement {
                    protected: &[bytes(byte, 1)],
                    ..place(&windows)
                },
            )
        };
        assert_eq!(
            check(untouched).unwrap().stores[0].bytes,
            bytes(first, width)
        );
        assert_eq!(
            check(hit),
            Err(E::Alias {
                entry: ROOT,
                site: 0x104,
                address: hit,
                other: hit,
                target: Target::Protected(0)
            })
        );
    }
}

#[test]
fn psx_merge_lanes() {
    check_merge(|op| leaf(op, Permit::Disjoint));
}

#[cfg(feature = "allegrex-core")]
#[test]
fn allegrex_merge_lanes() {
    use program_analysis::calls::verify_allegrex;
    check_merge(|op| {
        let body = [
            (ROOT, allegrex::decode_word(JR, ROOT).unwrap()),
            (0x104, allegrex::decode_word(op, 0x104).unwrap()),
        ];
        verify_allegrex(
            &[Function::new(ROOT, &body, Contract::default())],
            8,
            |_| true,
        )
        .unwrap()
    });
}

#[cfg(any(feature = "sh2-core", feature = "sh4-core"))]
fn check_slot(proof: Proof, width: u32) {
    let checked = proof
        .verify_store_aliases(ROOT, 0, place(&mirror(0x704)))
        .unwrap();
    assert_eq!(
        checked.stores,
        [StoreSpan {
            entry: ROOT,
            site: 0x102,
            bytes: bytes(0x1700, width),
            word: None,
        }]
    );
    assert_eq!(
        proof.verify_store_aliases(ROOT, 0, place(&mirror(WORD + 1 - width))),
        Err(E::Alias {
            entry: ROOT,
            site: 0x102,
            address: 0x1700 + width - 1,
            other: WORD,
            target: Target::Word(WORD)
        })
    );
}

#[cfg(feature = "sh2-core")]
#[test]
fn sh2_predecrement_slot_uses_the_new_pointer() {
    use program_analysis::calls::verify_sh2_with_words;
    use sh2::{Location::Register, Register as R, decode_word};
    let body = [
        (ROOT, decode_word(0x000b).unwrap()),  // RTS
        (0x102, decode_word(0x2406).unwrap()), // MOV.L R0,@-R4
    ];
    let contract = Contract {
        requires: &[(Register(R::R4), 0x1704..=0x1704)],
        ..Default::default()
    };
    let proof = verify_sh2_with_words(
        &[Function::new(ROOT, &body, contract)],
        4,
        &[],
        &[WORD],
        |_| Permit::Disjoint,
    )
    .unwrap();
    check_slot(proof.graph, 4);
}

#[cfg(feature = "sh4-core")]
#[test]
fn sh4_all_primary_profiles_and_fmov_size() {
    use program_analysis::calls::verify_sh4_with_words;
    use sh4::{
        FpscrState, FpuPrecision, FpuTransferSize, GeneralRegisterLocation::Primary,
        Location::General, Register as R, decode_word,
    };
    let contract = Contract {
        requires: &[(General(Primary(R::R4)), 0x1700..=0x1700)],
        ..Default::default()
    };
    for pr in [FpuPrecision::Single, FpuPrecision::Double] {
        for (sz, width) in [(FpuTransferSize::Single, 4), (FpuTransferSize::Pair, 8)] {
            let mode = FpscrState::new(pr, sz);
            let verify = |slot| {
                let body = [
                    (ROOT, decode_word(0x000b, mode).unwrap()), // RTS
                    (0x102, decode_word(slot, mode).unwrap()),
                ];
                verify_sh4_with_words(
                    &[Function::new(ROOT, &body, contract)],
                    mode,
                    4,
                    &[],
                    &[WORD],
                    |_| Permit::Disjoint,
                )
                .unwrap()
                .graph
            };
            check_slot(verify(0x2402), 4); // MOV.L R0,@R4
            if pr == FpuPrecision::Single {
                check_slot(verify(0xf40a), width); // FMOV FR0 or DR0,@R4
            }
            // PREF may write a store queue to a destination outside R4.
            assert_eq!(
                verify(0x0483).verify_store_aliases(ROOT, 0, place(&mirror(0x1700))),
                Err(E::Unresolved {
                    entry: ROOT,
                    site: 0x102
                })
            );
        }
    }
}
