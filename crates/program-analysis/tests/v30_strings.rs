//! NEC U11301E, CMPBK, CMPM, MOVBK, STM, LDM and pp. 124–128.
//! Literal opcode and address witnesses, independent of operand extraction.
#![cfg(feature = "v30")]
use program_analysis::{
    ByteSpan,
    alignment::Error,
    memory::{
        Policy, Reason,
        strings::{Exit, Flags, Operation, Repeat, Role},
    },
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
};
use v30::{
    AnalysisPoint, CodeLocation, Flag, Instruction as I, InterruptState,
    Location::{self as L, Register16 as W, SegmentRegister as S},
    Register16 as R,
    SegmentRegister::{CS, DS, ES, SS},
    decode_bytes,
};

const AT: AnalysisPoint = AnalysisPoint::new(
    CodeLocation {
        seg: 0x5678,
        off: 0x200,
    },
    InterruptState::Disabled,
);
const DF: L = L::Flag(Flag::Direction);

fn lookup(values: &[(L, u32)]) -> impl Fn(&L) -> Option<u32> + Copy {
    move |name| values.iter().find(|(l, _)| l == name).map(|(_, n)| *n)
}

fn native(code: &[u8], values: &[(L, u32)]) -> Result<Repeat, Error> {
    let decoded = decode_bytes(code).unwrap();
    assert_eq!(decoded.byte_len, code.len());
    Repeat::v30(&decoded.instruction, &AT, lookup(values))
}

fn span(first: u32, width: u32) -> ByteSpan {
    ByteSpan::new(first, width).unwrap()
}

#[test]
fn zero_count_means_no_access_even_if_df_and_all_addresses_are_unknown() {
    for code in [
        [0xf3, 0xa5],
        [0xf3, 0xad],
        [0xf3, 0xaa],
        [0x64, 0xa7],
        [0xf2, 0xae],
    ] {
        let repeat = native(&code, &[(W(R::CX), 0)]).unwrap();
        assert_eq!(repeat.lengths(), 0..=0);
        assert_eq!(repeat.events().next(), None);
        assert_eq!(repeat.first_dependency(), None);
        repeat.verify_memory(&Policy::default()).unwrap();
        assert_eq!(
            repeat.exit(0),
            Some(Exit {
                cx: 0,
                si: None,
                di: None,
                flags: Flags::Unchanged
            })
        );
        assert_eq!(repeat.exit(1), None);
        assert_eq!(native(&code, &[]), Err(Error::Unresolved));
    }
    let skip = native(
        &[0xf3, 0xa7],
        &[(W(R::CX), 0), (W(R::SI), 0xffff), (W(R::DI), 0x10)],
    )
    .unwrap();
    let end = skip.exit(0).unwrap();
    assert_eq!((end.si, end.di), (Some(0xffff), Some(0x10)));
    assert!(end.flags.permits((true, true), (true, true)));
    assert!(!end.flags.permits((false, true), (true, true)));
}

#[test]
fn native_repeat_cmps_reads_es_first_but_applies_override_only_to_si() {
    // CW=2, IX=3, IY=0, DIR=1. The first word at offset zero is legal.
    let input = [
        (W(R::CX), 2),
        (DF, 1),
        (S(SS), 0x2222),
        (S(ES), 0x3333),
        (W(R::SI), 3),
        (W(R::DI), 0),
    ];
    let cmp = native(&[0x36, 0xf3, 0xa7], &input).unwrap();
    assert_eq!((cmp.operation(), cmp.width()), (Operation::Compare, 2));
    let order: Vec<_> = cmp
        .events()
        .map(|e| {
            (
                e.role,
                e.offset,
                e.access.kind,
                e.access.bytes,
                e.occurrence,
            )
        })
        .collect();
    assert_eq!(
        order,
        [
            (Role::Destination, 0, Read, span(0x33330, 2), Always),
            (Role::Source, 3, Read, span(0x22223, 2), Always),
            (
                Role::Destination,
                0xfffe,
                Read,
                span(0x4332e, 2),
                Conditional
            ),
            (Role::Source, 1, Read, span(0x22221, 2), Conditional),
        ]
    );
    let first = cmp.exit(1).unwrap();
    assert_eq!((first.cx, first.si, first.di), (1, Some(1), Some(0xfffe)));
    let last = cmp.exit(2).unwrap();
    assert_eq!((last.cx, last.si, last.di), (0, Some(0xffff), Some(0xfffc)));
    // Omitting just the last conditional source must still fail.
    let failure = cmp
        .verify_memory(&Policy {
            readable: &[span(0x33330, 0x10000), span(0x22223, 2)],
            ..Policy::default()
        })
        .unwrap_err();
    assert_eq!(failure.event.iteration, 1);
    assert_eq!(
        failure.reason,
        Reason::Outside {
            bytes: span(0x22221, 2)
        }
    );
}

#[cfg(feature = "v30mz")]
#[test]
fn mz_repe_cmps_reads_ix_first_and_excludes_carry_prefixes() {
    // A13761E §1.3 p. 15. Same byte sequence and placement, opposite order.
    let input = [
        (W(R::CX), 1),
        (DF, 0),
        (S(ES), 0x1111),
        (W(R::SI), 2),
        (W(R::DI), 7),
    ];
    let code = [0x2e, 0xf3, 0xa6];
    let instruction = v30mz::decode_bytes(&code).unwrap();
    let mz = Repeat::v30mz(instruction.instruction(), &AT, lookup(&input)).unwrap();
    let order = |r: Repeat| {
        r.events()
            .map(|e| e.access.bytes.first())
            .collect::<Vec<_>>()
    };
    assert_eq!(order(mz), [0x56782, 0x11117]);
    assert_eq!(order(native(&code, &input).unwrap()), [0x11117, 0x56782]);
    for prefix in [0x64, 0x65] {
        assert!(v30mz::decode_bytes(&[prefix, 0xa6]).is_err());
    }
}

#[test]
fn subtraction_results_constrain_only_non_exhausting_stops() {
    // Each column is a possible final subtraction against 7: 9-7, 7-7, 2-7.
    // Entries mark whether that result stops the instruction with CX left.
    for (prefix, stop) in [
        (0xf3, [true, false, true]),  // REPE
        (0xf2, [false, true, false]), // REPNE
        (0x65, [true, true, false]),  // REPC
        (0x64, [false, false, true]), // REPNC
    ] {
        for opcode in [0xa6, 0xaf] {
            let input = [
                (W(R::CX), 3),
                (W(R::SI), 4),
                (W(R::DI), 6),
                (S(DS), 7),
                (S(ES), 0x1000),
                (DF, 0),
                (L::Flag(Flag::Carry), 1),
                (L::Flag(Flag::Zero), 1),
            ];
            let repeat = native(&[prefix, opcode], &input).unwrap();
            assert_eq!(repeat.lengths(), 1..=3);
            assert_eq!(repeat.exit(0), None);
            assert_eq!(repeat.exit(4), None);
            for k in [1, 2, 3] {
                let end = repeat.exit(k).unwrap();
                assert_eq!(end.cx, 3 - k);
                for (lhs, early) in [9, 7, 2].into_iter().zip(stop) {
                    let flags = (lhs == 7, lhs < 7);
                    assert_eq!(end.flags.permits((true, true), flags), early || k == 3);
                }
                assert!(!end.flags.permits((false, false), (true, true)));
            }
        }
    }
}

#[test]
fn unused_registers_and_count_only_motion() {
    let load = native(
        &[0x2e, 0xf3, 0xac],
        &[
            (W(R::CX), 2),
            (W(R::SI), 0xffff),
            (W(R::DI), 0x44),
            (DF, 0),
            (S(CS), 2),
        ],
    )
    .unwrap();
    assert_eq!(load.lengths(), 2..=2);
    assert_eq!(load.exit(1), None);
    assert_eq!(
        load.exit(2),
        Some(Exit {
            cx: 0,
            si: Some(1),
            di: Some(0x44),
            flags: Flags::Unchanged,
        })
    );
    assert_eq!(
        load.events().map(|e| e.access.bytes).collect::<Vec<_>>(),
        [span(0x6677f, 1), span(0x56780, 1),]
    );
    let store = native(
        &[0xf3, 0xab],
        &[
            (W(R::CX), 0xffff),
            (DF, 1),
            (S(ES), 0x3000),
            (W(R::DI), 0xfffe),
        ],
    )
    .unwrap();
    assert_eq!(store.lengths(), 0xffff..=0xffff);
    assert_eq!(
        store.exit(0xffff),
        Some(Exit {
            cx: 0,
            si: None,
            di: Some(0),
            flags: Flags::Unchanged,
        })
    );
    let e = store.events().next().unwrap();
    assert_eq!((e.access.kind, e.access.bytes), (Write, span(0x3fffe, 2)));
}

#[test]
fn only_the_bus_boundary_splits_a_word_permission() {
    let store = |di| {
        native(
            &[0xf3, 0xab],
            &[(W(R::CX), 1), (DF, 1), (S(ES), 0xffff), (W(R::DI), di)],
        )
        .unwrap()
    };
    let split = store(0xf);
    let pieces: Vec<_> = split.events().map(|e| (e.offset, e.access.bytes)).collect();
    assert_eq!(pieces, [(0xf, span(0xfffff, 1)), (0xf, span(0, 1))]);
    let allow = Policy {
        writable: &[span(0xfffff, 1), span(0, 1)],
        ..Policy::default()
    };
    split.verify_memory(&allow).unwrap();
    let deny_tail = Policy {
        protected: &[span(0, 1)],
        ..allow
    };
    assert_eq!(
        split.verify_memory(&deny_tail).unwrap_err().reason,
        Reason::Protected {
            region: 0,
            address: 0
        }
    );
    // An ordinary odd address still needs a single interval covering both bytes.
    let disjoint = Policy {
        writable: &[span(0xffffd, 1), span(0xffffe, 1)],
        ..Policy::default()
    };
    assert_eq!(
        store(0xd).verify_memory(&disjoint).unwrap_err().reason,
        Reason::Outside {
            bytes: span(0xffffd, 2)
        }
    );
}

#[test]
fn uncertain_segment_crossing_refuses_even_a_later_possible_comparison() {
    let scan = |di, df, cx| {
        native(
            &[0xf2, 0xaf],
            &[(W(R::CX), cx), (DF, df), (S(ES), 0), (W(R::DI), di)],
        )
    };
    assert_eq!(scan(0xffff, 0, 1), Err(Error::Unsupported));
    assert_eq!(scan(0xfffb, 0, 3), Err(Error::Unsupported));
    assert_eq!(scan(1, 1, 2), Err(Error::Unsupported));
    // Ending *at* FFFFh, without an access there, is allowed.
    assert_eq!(
        scan(0xfffb, 0, 2).unwrap().exit(2).unwrap().di,
        Some(0xffff)
    );
    assert_eq!(scan(1, 1, 1).unwrap().exit(1).unwrap().di, Some(0xffff));
    let copy = native(
        &[0xf3, 0xa5],
        &[
            (W(R::CX), 2),
            (DF, 0),
            (S(DS), 0),
            (S(ES), 0),
            (W(R::SI), 0xfffd),
            (W(R::DI), 0),
        ],
    );
    assert_eq!(copy, Err(Error::Unsupported));
}

#[test]
fn write_dependency_accounts_for_read_before_write_lanes_and_segment_aliases() {
    let copy = |ds, si, es, di, backward| {
        native(
            &[0xf3, 0xa5],
            &[
                (W(R::CX), 2),
                (DF, backward),
                (S(DS), ds),
                (S(ES), es),
                (W(R::SI), si),
                (W(R::DI), di),
            ],
        )
        .unwrap()
    };
    // Same iteration overlap does not change that iteration's earlier read.
    assert_eq!(copy(0x1001, 0, 0x1000, 0x10, 0).first_dependency(), None);
    // A backwards move can reach the second byte of an earlier write.
    let alias = copy(0x1000, 0x32, 0x1001, 0x1f, 1)
        .first_dependency()
        .unwrap();
    assert_eq!(
        (alias.write.iteration, alias.read.iteration, alias.address),
        (0, 1, 0x10030)
    );
    assert_eq!(alias.write.access.bytes, span(0x1002f, 2));
    assert_eq!(alias.read.access.bytes, span(0x10030, 2));
    // Only the high byte of the bus-wrapping read overlaps an earlier write.
    let alias = copy(0xffff, 0xd, 0, 0, 0).first_dependency().unwrap();
    assert_eq!(alias.address, 0);
    assert_eq!(alias.read.access.bytes, span(0, 1));
    assert_eq!(alias.write.access.bytes, span(0, 2));
    // Only the high byte of the earlier write overlaps the next read.
    let alias = copy(0, 0xfffe, 0xffff, 0xf, 0).first_dependency().unwrap();
    assert_eq!(alias.address, 0);
    assert_eq!(alias.write.access.bytes, span(0, 1));
    assert_eq!(alias.read.access.bytes, span(0, 2));
}

#[test]
fn unsupported_forms_and_unresolved_inputs_are_not_empty_plans() {
    for ins in [
        I::Movsb,
        I::Repne(Box::new(I::Lodsb)),
        I::BusLock(Box::new(I::Rep(Box::new(I::Movsb)))),
        I::SegmentOverride {
            segment: SS,
            instruction: Box::new(I::Rep(Box::new(I::Stosw))),
        },
    ] {
        assert_eq!(Repeat::v30(&ins, &AT, |_| Some(0)), Err(Error::Unsupported));
    }
    for opcode in [0x6c, 0x6f] {
        assert_eq!(
            native(&[0xf3, opcode], &[(W(R::CX), 0)]),
            Err(Error::Unsupported)
        );
    }
    let input = [
        (W(R::CX), 1),
        (DF, 0),
        (S(DS), 0x1111),
        (S(ES), 0),
        (W(R::SI), 1),
        (W(R::DI), 2),
    ];
    for i in 0..input.len() {
        let mut short = input.to_vec();
        short.remove(i);
        assert_eq!(native(&[0xf3, 0xa4], &short), Err(Error::Unresolved));
        let mut wide = input.clone();
        wide[i].1 = if i == 1 { 2 } else { 0x10000 };
        assert_eq!(native(&[0xf3, 0xa4], &wide), Err(Error::Unresolved));
    }
}
