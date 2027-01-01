//! Byte listings and concrete boundary addresses from the stack cycles in
//! verification/stack-storage.md. The storage map is independent of the code.
#![cfg(any(
    feature = "arm7tdmi",
    feature = "m68000-core",
    feature = "z80-core",
    feature = "w65c816"
))]

use program_analysis::{
    ByteSpan,
    frames::{Contract, StackError, verify_calls},
    memory::StorageWindow,
};

const IDENTITY: &[StorageWindow] = &[StorageWindow {
    logical: ByteSpan::ALL,
    space: 0,
    offset: 0,
}];

fn span(first: u32, bytes: u32) -> ByteSpan {
    ByteSpan::new(first, bytes).unwrap()
}

#[cfg(feature = "z80-core")]
mod zilog {
    use super::*;
    use program_analysis::{
        frames::{Call, StackBounds, StackTarget, z80::certify},
        memory::StorageError,
    };
    use z80::{
        Instruction as I,
        StackRegister::{Bc, De},
    };

    fn chain() -> StackBounds {
        let contract = Contract {
            alignment: 1,
            preserves: &[],
            returns: (),
            calls: &[],
        };
        let outer = certify(
            &[
                (0, I::Push(Bc)),
                (1, I::Call(0x4000)),
                (4, I::Pop(Bc)),
                (5, I::Ret),
            ],
            0,
            &Contract {
                calls: &[Call {
                    input: 1,
                    target: 0x4000,
                    preserves: &[],
                    returns: (),
                }],
                ..contract
            },
        )
        .unwrap();
        let inner = certify(
            &[
                (0x4000, I::Push(De)),
                (0x4001, I::Pop(De)),
                (0x4002, I::Ret),
            ],
            0x4000,
            &contract,
        )
        .unwrap();
        verify_calls(&[outer, inner]).unwrap()
    }

    fn win(first: u32, size: u32, space: u32, offset: u32) -> StorageWindow {
        StorageWindow {
            logical: span(first, size),
            space,
            offset,
        }
    }

    #[test]
    fn a_bare_ret_still_protects_the_incoming_pc() {
        let leaf = certify(
            &[(0x1000, I::Ret)],
            0x1000,
            &Contract {
                alignment: 1,
                preserves: &[],
                calls: &[],
                returns: (),
            },
        )
        .unwrap();
        let b = verify_calls(&[leaf]).unwrap();
        let verify = |regions: &[_]| b.verify_storage(0, 0, span(0, 2), regions, IDENTITY);
        let result = verify(&[span(2, 1)]).unwrap();
        assert_eq!(result.private, None);
        assert_eq!(result.incoming, Some(span(0, 2)));
        assert!(matches!(
            verify(&[span(1, 1)]),
            Err(StackError::Alias {
                target: StackTarget::Protected(0),
                address: 1,
                other: 1
            })
        ));
    }

    #[test]
    fn the_two_pcs_and_two_saved_pairs_each_need_two_bytes() {
        // DE=7ffa/b, inner PC=7ffc/d, BC=7ffe/f, outer PC=8000/1.
        let bounds = chain();
        let check = |sp, area| bounds.verify_storage(0, sp, area, &[], IDENTITY);
        let r = check(0x8000, span(0x7ffa, 8)).unwrap();
        assert_eq!(r.private, Some(span(0x7ffa, 6)));
        assert_eq!(r.incoming, Some(span(0x8000, 2)));
        assert_eq!(r.returned_sp, 0x8002);
        for short in [span(0x7ffb, 7), span(0x7ffa, 7)] {
            assert!(matches!(
                check(0x8000, short),
                Err(StackError::Outside { .. })
            ));
        }
        for wrap in [5, 0xfffe, 0x10000] {
            assert_eq!(check(wrap, ByteSpan::ALL), Err(StackError::Range));
        }
        assert_eq!(check(0xfffd, ByteSpan::ALL).unwrap().returned_sp, 0xffff);
        assert_eq!(
            bounds.verify_storage(2, 0x8000, ByteSpan::ALL, &[], IDENTITY),
            Err(StackError::UnknownRoutine(2))
        );
        assert!(matches!(
            bounds.verify_storage(0, 0x4001, ByteSpan::ALL, &[], IDENTITY),
            Err(StackError::Alias {
                target: StackTarget::Code(_),
                ..
            })
        ));
    }

    #[test]
    fn adjacent_windows_check_self_aliases_code_and_protected_mirrors() {
        let b = chain();
        let check =
            |map: &[_]| b.verify_storage(0, 0x8000, span(0x7ffa, 8), &[span(0x9000, 2)], map);
        let original = [
            win(0x8000, 2, 1, 6),
            win(0x7ffa, 6, 1, 0),
            win(0, 6, 2, 0),
            win(0x4000, 3, 2, 6),
            win(0x9000, 2, 3, 0),
        ];
        check(&original).unwrap();
        let mut map = original;
        map[0].offset = 5;
        assert!(matches!(
            check(&map),
            Err(StackError::Alias {
                address: 0x7fff,
                other: 0x8000,
                target: StackTarget::Stack
            })
        ));
        let mut map = original;
        map[3] = win(0x4000, 3, 1, 7);
        assert!(matches!(
            check(&map),
            Err(StackError::Alias {
                address: 0x8001,
                other: 0x4000,
                target: StackTarget::Code(4)
            })
        ));
        let mut map = original;
        map[4] = win(0x9000, 2, 1, 0);
        assert!(matches!(
            check(&map),
            Err(StackError::Alias {
                address: 0x7ffa,
                other: 0x9000,
                target: StackTarget::Protected(0)
            })
        ));
        let mut map = original;
        map[3].offset = 5;
        assert!(matches!(
            check(&map),
            Err(StackError::Storage(StorageError::Overlap { .. }))
        ));
        for (i, missing) in [(0, 0x8001), (1, 0x7fff), (2, 5), (3, 0x4002), (4, 0x9001)] {
            let mut map = original;
            let first = map[i].logical.first();
            map[i].logical = span(first, missing - first);
            assert_eq!(
                check(&map),
                Err(StackError::Storage(StorageError::Unmapped(missing)))
            );
        }
    }
}

#[cfg(feature = "arm7tdmi")]
#[test]
fn lr_is_not_an_implicit_push_and_alignment_uses_the_selected_entry() {
    use arm7tdmi::{AnalysisPoint, ExecutionState::Arm, ProcessorMode::Irq, decode_arm_bytes};
    use program_analysis::frames::arm::certify_arm7;
    let body = |at, words: &[u32]| {
        let listing = words
            .iter()
            .enumerate()
            .map(|(i, w)| {
                (
                    at + 4 * i as u32,
                    decode_arm_bytes(&w.to_le_bytes()).unwrap(),
                )
            })
            .collect::<Vec<_>>();
        certify_arm7(
            &listing,
            AnalysisPoint::arm(at, Irq),
            &Contract {
                alignment: 8,
                preserves: &[],
                calls: &[],
                returns: Arm,
            },
        )
        .unwrap()
    };
    let b = verify_calls(&[
        body(0x1000, &[0xe12fff1e]),             // BX LR
        body(0x2000, &[0xe92d4010, 0xe8bd8010]), // STMDB / LDMIA
    ])
    .unwrap();
    let code = [StorageWindow {
        logical: span(0x1000, 0x1008),
        space: 0,
        offset: 0,
    }];
    let leaf = b.verify_storage(0, 0, span(0, 1), &[], &code).unwrap();
    assert_eq!(
        (leaf.private, leaf.incoming, leaf.returned_sp),
        (None, None, 0)
    );
    assert!(matches!(
        b.verify_storage(0, 4, ByteSpan::ALL, &[], IDENTITY),
        Err(StackError::Alignment { alignment: 8, .. })
    ));
    assert_eq!(
        b.verify_storage(1, 0, ByteSpan::ALL, &[], IDENTITY),
        Err(StackError::Range)
    );
    let pair = b.verify_storage(1, 8, span(0, 8), &[], IDENTITY).unwrap();
    assert_eq!(
        (pair.private, pair.incoming, pair.returned_sp),
        (Some(span(0, 8)), None, 8)
    );
    // A disjoint body is also protected, even if the entry never calls it.
    assert!(matches!(
        b.verify_storage(1, 0x1008, ByteSpan::ALL, &[], IDENTITY),
        Err(StackError::Alias { other: 0x1000, .. })
    ));
}

#[cfg(feature = "arm7tdmi")]
#[test]
fn thumb_push_lr_and_pop_pc_reserve_one_word() {
    use arm7tdmi::{
        AnalysisPoint, ExecutionState::Thumb, ProcessorMode::System, decode_thumb_bytes,
    };
    use program_analysis::frames::arm::certify_thumb7;
    let sub = certify_thumb7(
        &[
            (0x1000, decode_thumb_bytes(&[0, 0xb5]).unwrap()),
            (0x1002, decode_thumb_bytes(&[0, 0xbd]).unwrap()),
        ],
        AnalysisPoint::thumb(0x1000, System),
        &Contract {
            alignment: 4,
            preserves: &[],
            calls: &[],
            returns: Thumb,
        },
    )
    .unwrap();
    let b = verify_calls(&[sub]).unwrap();
    let result = b
        .verify_storage(0, 0x8000, span(0x7ffc, 4), &[span(0x8000, 4)], IDENTITY)
        .unwrap();
    assert_eq!(result.private, Some(span(0x7ffc, 4)));
    assert_eq!(result.incoming, None);
}

#[cfg(feature = "m68000-core")]
#[test]
fn rts_restores_full_a7_but_storage_uses_the_address_bus() {
    use m68000::{AnalysisPoint, CodeLocation, PrivilegeMode::User, verify_placed_program};
    use program_analysis::frames::m68000::certify;
    let pc = CodeLocation::new(0x0100_1000);
    // LINK A6,#-4 / UNLK A6 / RTS
    let code = verify_placed_program(&[0x4e, 0x56, 0xff, 0xfc, 0x4e, 0x5e, 0x4e, 0x75], pc)
        .unwrap()
        .into_iter()
        .map(|p| (p.location, p.instruction))
        .collect::<Vec<_>>();
    let r = certify(
        &code,
        AnalysisPoint::new(pc, User),
        &Contract {
            alignment: 2,
            preserves: &[],
            calls: &[],
            returns: (),
        },
    )
    .unwrap();
    let b = verify_calls(&[r]).unwrap();
    let check = |sp, protected: &[_]| b.verify_storage(0, sp, ByteSpan::ALL, protected, IDENTITY);
    let result = check(0xab00_8000, &[]).unwrap();
    assert_eq!(result.private, Some(span(0x7ff8, 8)));
    assert_eq!(result.incoming, Some(span(0x8000, 4)));
    assert_eq!(result.returned_sp, 0xab00_8004);
    assert!(matches!(
        check(0xab00_1008, &[]),
        Err(StackError::Alias { other: 0x1000, .. })
    ));
    assert_eq!(check(0xab00_0006, &[]), Err(StackError::Range));
    assert_eq!(check(0xabff_fffc, &[]), Err(StackError::Range));
    assert_eq!(
        check(0xab00_8000, &[span(0x0100_8000, 1)]),
        Err(StackError::ProtectedAddress(0))
    );
}

#[cfg(feature = "w65c816")]
#[test]
fn s_is_the_next_free_byte_and_bounds_depend_on_the_emulation_bit() {
    use program_analysis::frames::w65c816::certify;
    use w65c816::{
        AnalysisPoint, CodeLocation, CpuMode,
        ReturnAddressRule::{LongSubroutine, Subroutine},
        decode_bytes,
    };
    let body = |mode: CpuMode, long: bool| {
        let pc = |p| CodeLocation::new(0x80, p);
        let code = [0x48, 0x68, if long { 0x6b } else { 0x60 }]
            .into_iter()
            .enumerate()
            .map(|(i, b)| {
                (
                    pc(i as u16),
                    decode_bytes(&[b], mode.widths()).unwrap().instruction,
                )
            })
            .collect::<Vec<_>>();
        certify(
            &code,
            AnalysisPoint::new(pc(0), mode),
            &Contract {
                alignment: 1,
                preserves: &[],
                calls: &[],
                returns: if long { LongSubroutine } else { Subroutine },
            },
        )
        .unwrap()
    };
    let emu = verify_calls(&[body(CpuMode::Emulation, true)]).unwrap();
    let check = |sp| emu.verify_storage(0, sp, ByteSpan::ALL, &[], IDENTITY);
    let result = check(0x1fc).unwrap();
    assert_eq!(result.private, Some(span(0x1fc, 1)));
    assert_eq!(result.incoming, Some(span(0x1fd, 3)));
    assert_eq!(result.returned_sp, 0x1ff);
    let mirror = [
        StorageWindow {
            logical: span(0x1fc, 4),
            space: 1,
            offset: 0,
        },
        StorageWindow {
            logical: span(0x800000, 3),
            space: 1,
            offset: 3,
        },
    ];
    assert!(matches!(
        emu.verify_storage(0, 0x1fc, ByteSpan::ALL, &[], &mirror),
        Err(StackError::Alias {
            address: 0x1ff,
            other: 0x800000,
            ..
        })
    ));
    assert_eq!(check(0x101).unwrap().private, Some(span(0x101, 1)));
    for sp in [0xff, 0x100, 0x1fd, 0x200] {
        assert_eq!(check(sp), Err(StackError::Range));
    }
    let native = verify_calls(&[body(CpuMode::NATIVE_M16_X16, false)]).unwrap();
    let result = native
        .verify_storage(0, 0x100, span(0xff, 4), &[], IDENTITY)
        .unwrap();
    assert_eq!(result.private, Some(span(0xff, 2)));
    assert_eq!(result.incoming, Some(span(0x101, 2)));
    assert_eq!(result.returned_sp, 0x102);
    assert_eq!(
        native.verify_storage(0, 0xfffe, ByteSpan::ALL, &[], IDENTITY),
        Err(StackError::Range)
    );
}
