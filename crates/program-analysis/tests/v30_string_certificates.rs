//! NEC U11301E pp. 25–36, 61–64, 69–71 and 124–128. Supply arrival
//! tables by hand from the instruction bytes and the incoming bindings.
//! The producer is exercised separately, never as the expected answer.
#![cfg(feature = "v30")]
use program_analysis::{
    AnalysisError, ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{
        AllowedExit, CertificateBatchError as Batch, CertificateError as Bad, CompletionError,
        EntryErrors, ExitSite, Image, ImageContract, ImageEntry, ImageError, ImagePart,
        MappedError, Policy, Reason, StorageWindow, Violation,
        strings::{
            Direction::{Backward, Forward},
            StringCertificate as Cert, StringState as Row,
        },
    },
};
use typed_isa_core::AccessKind::{Read, Write};
use v30::{
    AnalysisPoint, CodeLocation, Flag, Instruction, InterruptState,
    Location::{self as L, Register16 as Word, SegmentRegister as Seg},
    Register8, Register16 as W,
    SegmentRegister::{DS, ES},
    V30,
};

const REGS: [L; 5] = [Word(W::CX), Word(W::SI), Word(W::DI), Seg(DS), Seg(ES)];
const START: [u32; 5] = [2, 0xfffe, 4, 0x1000, 0x2000];

fn pc(off: u16) -> CodeLocation {
    CodeLocation { seg: 0x3000, off }
}

fn at(off: u16) -> AnalysisPoint {
    AnalysisPoint::new(pc(off), InterruptState::Enabled)
}

fn code(raw: &[u8]) -> Vec<(CodeLocation, Instruction)> {
    v30::verify_placed_program(raw, pc(0))
        .unwrap()
        .into_iter()
        .map(|ins| (ins.location, ins.instruction))
        .collect()
}

fn inputs(values: [u32; 5]) -> [(L, u32); 5] {
    std::array::from_fn(|i| (REGS[i].clone(), values[i]))
}

fn graph(raw: &[u8], values: [u32; 5]) -> RegisterAnalysis<V30> {
    RegisterAnalysis::analyze_with_inputs(&code(raw), at(0), &REGS, &inputs(values)).unwrap()
}

fn row(values: [u32; 5]) -> Row {
    Row {
        direction: Forward,
        zero: None,
        carry: None,
        values: values.map(Some).to_vec(),
    }
}

fn one(r: Row) -> Cert {
    Cert {
        states: vec![vec![r]],
    }
}

fn span(first: u32, len: u32) -> ByteSpan {
    ByteSpan::new(first, len).unwrap()
}

#[test]
fn returning_to_a_repeat_requires_both_the_original_and_completed_state() {
    // REP MOVSB / JMP back to REP. Reentry with CX=0 preserves the
    // post-copy indices. SI wraps from FFFFh to 0000h.
    let g = graph(&[0xf3, 0xa4, 0xeb, 0xfc], START);
    let done = row([0, 0, 6, 0x1000, 0x2000]);
    let cert = Cert {
        states: vec![vec![done.clone(), row(START)], vec![done]],
    };
    let policy = Policy {
        readable: &[span(0x1fffe, 2)],
        writable: &[span(0x20004, 2)],
        protected: &[],
    };
    let check = |c: &Cert| c.check(&g, Some(Forward), &policy);
    check(&cert).unwrap();
    for (i, error) in [
        (
            0,
            Bad::MissingSuccessor {
                input: 1,
                successor: 0,
            },
        ),
        (1, Bad::MissingEntry),
    ] {
        let mut bad = cert.clone();
        bad.states[0].remove(i);
        assert_eq!(check(&bad), Err(error));
    }
    assert_eq!(cert.check(&g, None, &policy), Err(Bad::MissingEntry));
    let mut extra = cert.clone();
    extra.states[0].insert(0, row([2, 0xfffe, 5, 0x1000, 0x2000]));
    assert_eq!(
        check(&extra),
        Err(Bad::Obligation(Violation::Operand {
            input: 0,
            operand: 3,
            kind: Write,
            reason: Reason::Outside {
                bytes: span(0x20006, 1)
            },
        }))
    );
}

#[test]
fn an_ordinary_loop_must_justify_its_self_edge_and_fallthrough() {
    // LOOP $ / REP STOSB. Count 2 takes the backedge with 1, then
    // reaches the string with 0. No memory grant is needed.
    let g = graph(&[0xe2, 0xfe, 0xf3, 0xaa], START);
    let count = |cx| row([cx, 0xfffe, 4, 0x1000, 0x2000]);
    let cert = Cert {
        states: vec![vec![count(2), count(1)], vec![count(0)]],
    };
    let check = |c: &Cert| c.check(&g, Some(Forward), &Policy::default());
    check(&cert).unwrap();
    for successor in 0..2 {
        let mut bad = cert.clone();
        bad.states[successor].pop();
        assert_eq!(
            check(&bad),
            Err(Bad::MissingSuccessor {
                input: 0,
                successor
            })
        );
    }
}

#[test]
fn comparison_results_keep_their_own_count_indices_and_store() {
    // REPE CMPSB / JCXZ out / MOV [DI],AL. Only an unequal first
    // comparison leaves a nonzero count. A final comparison may also
    // be equal. The scalar store uses DS.
    let g = graph(&[0xf3, 0xa6, 0xe3, 2, 0x88, 5], START);
    let outcome = |v, zero, carry| Row {
        zero: Some(zero),
        carry: Some(carry),
        ..row(v)
    };
    let first = [1, 0xffff, 5, 0x1000, 0x2000];
    let last = [0, 0, 6, 0x1000, 0x2000];
    let early = vec![outcome(first, false, true), outcome(first, false, false)];
    let mut stops = early.clone();
    stops.extend([
        outcome(last, true, false),
        outcome(last, false, true),
        outcome(last, false, false),
    ]);
    let cert = Cert {
        states: vec![vec![row(START)], stops, early],
    };
    let policy = Policy {
        readable: &[span(0x1fffe, 2), span(0x20004, 2)],
        writable: &[span(0x10005, 1)],
        protected: &[],
    };
    let check = |c: &Cert| c.check(&g, Some(Forward), &policy);
    check(&cert).unwrap();
    let missing = Err(Bad::MissingSuccessor {
        input: 0,
        successor: 1,
    });
    for i in 0..5 {
        let mut bad = cert.clone();
        bad.states[1].remove(i);
        assert_eq!(check(&bad), missing);
    }
    // Preserve every column's set of values but swap the pairing.
    for cell in [0, 1, 2] {
        let mut bad = cert.clone();
        let (first, last) = bad.states[1].split_at_mut(2);
        std::mem::swap(&mut first[0].values[cell], &mut last[0].values[cell]);
        assert_eq!(check(&bad), missing);
    }
    let mut bad = cert.clone();
    bad.states[1][2].zero = Some(false);
    bad.states[1][1].zero = Some(true);
    assert_eq!(check(&bad), missing);
    let mut omitted = cert.clone();
    omitted.states[2].pop();
    assert_eq!(
        check(&omitted),
        Err(Bad::MissingSuccessor {
            input: 1,
            successor: 2
        })
    );
    assert_eq!(
        cert.check(
            &g,
            Some(Forward),
            &Policy {
                writable: &[],
                ..policy
            }
        ),
        Err(Bad::Obligation(Violation::Operand {
            input: 2,
            operand: 0,
            kind: Write,
            reason: Reason::Outside {
                bytes: span(0x10005, 1)
            },
        }))
    );
    // A weaker proposal may also prove the graph. Neither SI nor the
    // comparison flags are needed once the exit count is known.
    let mut wide = cert;
    for r in wide.states[1..].iter_mut().flatten() {
        r.values[1] = None;
        r.zero = None;
        r.carry = None;
    }
    check(&wide).unwrap();
}

#[test]
fn a_long_search_forgets_written_cells_but_still_requires_the_last_read() {
    // REPE SCASB / NOP at CX=257. All three unsigned comparisons
    // remain possible on exhaustion, including equality without borrow.
    let initial = [257, 0, 4, 0x1000, 0x2000];
    let g = graph(&[0xf3, 0xae, 0x90], initial);
    let stops = [(true, false), (false, false), (false, true)].map(|(z, c)| {
        let mut r = row(initial);
        r.values[0] = None;
        r.values[2] = None;
        r.zero = Some(z);
        r.carry = Some(c);
        r
    });
    let cert = Cert {
        states: vec![vec![row(initial)], stops.into()],
    };
    let check = |c: &Cert, n| {
        c.check(
            &g,
            Some(Forward),
            &Policy {
                readable: &[span(0x20004, n)],
                ..Policy::default()
            },
        )
    };
    check(&cert, 257).unwrap();
    assert_eq!(
        check(&cert, 256),
        Err(Bad::Obligation(Violation::Operand {
            input: 0,
            operand: 256,
            kind: Read,
            reason: Reason::Outside {
                bytes: span(0x20104, 1)
            },
        }))
    );
    for cell in [0, 2] {
        let mut bad = cert.clone();
        bad.states[1][0].values[cell] = Some(0);
        assert_eq!(
            check(&bad, 257),
            Err(Bad::MissingSuccessor {
                input: 0,
                successor: 1
            })
        );
    }
}

#[test]
fn invalid_views_and_invented_inputs_fail_even_on_a_noop() {
    let locations = [
        Word(W::CX),
        L::Register8(Register8::CH),
        Seg(DS),
        L::Flags,
        L::Flag(Flag::Sign),
        L::Flag(Flag::Direction),
        L::Flag(Flag::Zero),
        L::Flag(Flag::Carry),
    ];
    let g = RegisterAnalysis::<V30>::analyze(&code(&[0x90]), at(0), &locations).unwrap();
    let mut seed = row(START);
    seed.values = vec![None; locations.len()];
    seed.values[5] = Some(0);
    let check = |c: &Cert| c.check(&g, Some(Forward), &Policy::default());
    check(&one(seed.clone())).unwrap();
    assert_eq!(
        check(&Cert::default()),
        Err(Bad::PointCount {
            expected: 1,
            actual: 0
        })
    );
    let invalid = Err(Bad::InvalidState { input: 0, state: 1 });
    let mut c = one(seed.clone());
    c.states[0].push(seed.clone());
    c.states[0][1].values.pop();
    assert_eq!(check(&c), invalid);
    for (i, n) in [65536, 256, 65536, 65536, 2, 1, 1, 0]
        .into_iter()
        .enumerate()
    {
        c.states[0][1] = seed.clone();
        c.states[0][1].values[i] = Some(n);
        assert_eq!(check(&c), invalid);
    }
    for r in &mut c.states[0] {
        *r = seed.clone();
        r.values[0] = Some(1);
    }
    c.states[0][1].values[0] = Some(2);
    assert_eq!(check(&c), Err(Bad::MissingEntry));
}

#[test]
fn unresolved_values_and_unsupported_strings_cannot_hide_behind_a_certificate() {
    let deny = Policy::default();
    let check = |raw: &[u8], values: [u32; 5], bound| {
        let g = RegisterAnalysis::<V30>::analyze_with_inputs(
            &code(raw),
            at(0),
            &REGS,
            &inputs(values)[..bound],
        )
        .unwrap();
        let mut r = row(values);
        r.values[bound..].fill(None);
        one(r).check(&g, Some(Forward), &deny)
    };
    let fail = |operand, kind, error| {
        Err(Bad::Obligation(Violation::Operand {
            input: 0,
            operand,
            kind,
            reason: Reason::Address(error),
        }))
    };
    let zero = [0; 5];
    check(&[0xf3, 0xa4], zero, 1).unwrap();
    assert_eq!(
        check(&[0xf3, 0xa4], zero, 0),
        fail(0, Read, Error::Unresolved)
    );
    assert_eq!(
        check(&[0xf3, 0xa4], START, 4),
        fail(1, Write, Error::Unresolved)
    );
    assert_eq!(
        check(&[0xf3, 0x6c], zero, 1),
        fail(0, Read, Error::Unsupported)
    );
    assert_eq!(
        check(&[0xf3, 0xab], [2, 0, 0xfffd, 0, 0], 5),
        fail(1, Write, Error::Unsupported)
    );
    // A physical bus wrap is two obligations even for one word.
    let v = [1, 0, 15, 0, 0xffff];
    let g = graph(&[0xf3, 0xab], v);
    let granted = Policy {
        writable: &[span(0xfffff, 1)],
        ..deny
    };
    assert_eq!(
        one(row(v)).check(&g, Some(Forward), &granted),
        Err(Bad::Obligation(Violation::Operand {
            input: 0,
            operand: 1,
            kind: Write,
            reason: Reason::Outside { bytes: span(0, 1) }
        }))
    );
}

#[test]
fn a_skipped_comparison_still_reaches_the_next_instruction_with_the_same_flags() {
    // STC / STD / REPE CMPSB / JC out / MOV [DI],AL. CX=0 preserves
    // the incoming CF, so there are no comparison reads or scalar writes.
    let initial = [0, 1, 4, 0x1000, 0x2000];
    let g = graph(&[0xf9, 0xfd, 0xf3, 0xa6, 0x72, 2, 0x88, 5], initial);
    let carry = Row {
        carry: Some(true),
        ..row(initial)
    };
    let before = Row {
        direction: Backward,
        ..carry.clone()
    };
    let mut cert = Cert {
        states: vec![
            vec![row(initial)],
            vec![carry],
            vec![before.clone()],
            vec![before],
            vec![],
        ],
    };
    let check = |c: &Cert| c.check(&g, Some(Forward), &Policy::default());
    check(&cert).unwrap();
    cert.states[3].clear();
    assert_eq!(
        check(&cert),
        Err(Bad::MissingSuccessor {
            input: 2,
            successor: 3
        })
    );
}

#[test]
fn exported_arrivals_recheck_flags_and_changed_permissions() {
    // CLD / REPE SCASB / JNE out / JNC out / MOV [DI],AL. Only
    // ZF=CF=1 would reach the write. At zero count that pair is legal.
    let raw = [0xfc, 0xf3, 0xae, 0x75, 4, 0x73, 2, 0x88, 5];
    let tracked = [
        L::Flag(Flag::Direction),
        L::Flag(Flag::Zero),
        L::Flag(Flag::Carry),
    ];
    let locations = [REGS.as_slice(), tracked.as_slice()].concat();
    for cx in [0, 1, 257] {
        let initial = [cx, 0, 4, 0x1000, 0x2000];
        let g = RegisterAnalysis::<V30>::analyze_with_inputs(
            &code(&raw),
            at(0),
            &locations,
            &inputs(initial),
        )
        .unwrap();
        let analysis = g.with_strings(None).unwrap();
        let c = analysis.certificate();
        let policy = Policy {
            readable: &[span(0x20004, 257)],
            ..Policy::default()
        };
        let result = c.check(analysis.ordinary(), None, &policy);
        if cx == 0 {
            assert_eq!(
                result,
                Err(Bad::Obligation(Violation::Operand {
                    input: 4,
                    operand: 0,
                    kind: Write,
                    reason: Reason::Outside {
                        bytes: span(0x10004, 1)
                    },
                }))
            );
        } else {
            result.unwrap();
            assert!(c.states[4].is_empty());
            let mut extra = c;
            let state = extra.states[0][0].clone();
            extra.states[4].push(state);
            assert!(matches!(
                extra.check(analysis.ordinary(), None, &policy),
                Err(Bad::Obligation(Violation::Operand {
                    input: 4,
                    kind: Write,
                    ..
                }))
            ));
        }
    }
}

#[cfg(feature = "v30mz")]
#[test]
fn the_profile_supplies_the_compare_read_order() {
    // REPE CMPSB. V30 reads ES:DI first, MZ reads DS:SI first.
    let raw = [0xf3, 0xa6];
    let code = v30mz::verify_placed_program(&raw, pc(0))
        .unwrap()
        .into_iter()
        .map(|op| (op.location, op.instruction))
        .collect::<Vec<_>>();
    let mz =
        RegisterAnalysis::<v30mz::V30Mz>::analyze_with_inputs(&code, at(0), &REGS, &inputs(START))
            .unwrap();
    let deny = Policy::default();
    let cert = one(row(START));
    let first = |n| {
        Err(Bad::Obligation(Violation::Operand {
            input: 0,
            operand: 0,
            kind: Read,
            reason: Reason::Outside { bytes: span(n, 1) },
        }))
    };
    assert_eq!(
        cert.check(&graph(&raw, START), Some(Forward), &deny),
        first(0x20004)
    );
    assert_eq!(cert.check(&mz, Some(Forward), &deny), first(0x1fffe));
}

#[test]
fn a_code_segment_override_uses_the_new_placement_on_every_check() {
    // CS:REP MOVSB. Reuse the same proposal after moving the code. DS
    // remains readable and unchanged, but the new source needs a grant.
    let initial = [1, 0x10, 4, 0x1000, 0x2000];
    let cert = one(row(initial));
    let policy = Policy {
        readable: &[span(0x10010, 1), span(0x30010, 1)],
        writable: &[span(0x20004, 1)],
        protected: &[],
    };
    let check = |seg| {
        let point = AnalysisPoint::new(CodeLocation { seg, off: 0 }, InterruptState::Enabled);
        let mut items = code(&[0x2e, 0xf3, 0xa4]);
        items[0].0 = point.location;
        let g =
            RegisterAnalysis::<V30>::analyze_with_inputs(&items, point, &REGS, &inputs(initial))
                .unwrap();
        cert.check(&g, Some(Forward), &policy)
    };
    check(0x3000).unwrap();
    assert_eq!(
        check(0x4000),
        Err(Bad::Obligation(Violation::Operand {
            input: 0,
            operand: 0,
            kind: Read,
            reason: Reason::Outside {
                bytes: span(0x40010, 1)
            },
        }))
    );
}

fn window(first: u32, len: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: span(first, len),
        space: 1,
        offset,
    }
}

#[test]
fn image_checks_include_detached_instructions_and_storage_aliases() {
    let mut items = code(&[0xf3, 0xaa]);
    items.insert(0, (pc(8), Instruction::Nop));
    let image = Image::<V30>::new(&items).prepare().unwrap();
    let policy = Policy {
        writable: &[span(0x30007, 2), span(0x20004, 2)],
        ..Policy::default()
    };
    let entry = |inputs| ImageEntry {
        point: at(0),
        locations: &REGS,
        inputs,
    };
    // Original input 1 writes the last byte of detached input 0 through
    // a different segment. Graph index 0 still names the store.
    let alias = [2, 0, 0x17, 0, 0x2fff];
    let other = inputs(alias);
    assert!(matches!(
        image.check_string_certificate(&entry(&other), Some(Forward), &one(row(alias)), &policy),
        Err(Bad::Obligation(ImageError::Write {
            input: 1,
            operand: 1,
            part: ImagePart::Instruction(0),
            address: 0x30008
        }))
    ));
    let values = inputs(START);
    let start = entry(&values);
    let cert = one(row(START));
    image
        .check_string_certificate(&start, Some(Forward), &cert, &policy)
        .unwrap();
    let code = window(0x30000, 9, 0);
    let mapped = image
        .map_storage(&[code, window(0x20004, 2, 7)], &policy)
        .unwrap();
    assert!(matches!(
        mapped.check_string_certificate(&start, Some(Forward), &cert),
        Err(Bad::Obligation(MappedError::Alias {
            input: 1,
            operand: 1,
            address: 0x20005,
            alias: 0x30008,
            ..
        }))
    ));
    let gap = image
        .map_storage(&[code, window(0x20004, 1, 7)], &policy)
        .unwrap();
    assert!(matches!(
        gap.check_string_certificate(&start, Some(Forward), &cert),
        Err(Bad::Obligation(MappedError::Unmapped {
            input: 1,
            operand: 1,
            address: 0x20005
        }))
    ));

    // Even a structurally unreachable encoding must fit in the segment.
    items[0] = (pc(0xffff), Instruction::Rep(Box::new(Instruction::Movsb)));
    assert!(matches!(
        Image::<V30>::new(&items).prepare(),
        Err(ImageError::Analysis(AnalysisError::Encoding(0)))
    ));
}

#[test]
fn complete_images_rebind_each_direction_and_the_external_target() {
    let items = code(&[0xf3, 0xaa]);
    let image = Image::<V30>::new(&items).prepare().unwrap();
    let values = inputs(START);
    let entries = [Forward, Backward].map(|dir| {
        (
            ImageEntry {
                point: at(0),
                locations: &REGS,
                inputs: &values,
            },
            Some(dir),
        )
    });
    let certs = [Forward, Backward].map(|direction| {
        one(Row {
            direction,
            ..row(START)
        })
    });
    let exits = [0, 1].map(|entry| {
        (
            ExitSite {
                entry,
                input: 0,
                slot_owner: None,
            },
            AllowedExit::External(at(2)),
        )
    });
    let contract = ImageContract {
        exits: &exits,
        old_reads: &[],
    };
    let policy = Policy {
        writable: &[span(0x20003, 3)],
        ..Policy::default()
    };
    let check = |entries: &[_], certs: &[_]| {
        image.check_string_certified_complete(entries, certs, &policy, &contract)
    };
    assert_eq!(check(&entries, &certs).unwrap().analyses().len(), 2);
    assert!(matches!(
        check(&[], &[]),
        Err(Batch::Complete(CompletionError::Entries(
            EntryErrors::Empty
        )))
    ));
    assert!(matches!(
        check(&entries, &certs[..1]),
        Err(Batch::Count {
            entries: 2,
            certificates: 1
        })
    ));
    assert!(matches!(
        check(&entries[..1], &certs),
        Err(Batch::Count {
            entries: 1,
            certificates: 2
        })
    ));
    let mut swapped = certs.clone();
    swapped.reverse();
    assert!(matches!(
        check(&entries, &swapped),
        Err(Batch::Complete(CompletionError::Entries(EntryErrors::Failed(v))))
            if matches!(v.as_slice(), [(0, Bad::MissingEntry), (1, Bad::MissingEntry)])
    ));
    let data = window(0x20003, 3, 100);
    let check_map = |code_len, p: &Policy<'_>| {
        image
            .map_storage(&[window(0x30000, code_len, 0), data], p)
            .unwrap()
            .check_string_certified_complete(&entries, &certs, &contract)
    };
    check_map(3, &policy).unwrap();
    assert!(matches!(
        check_map(2, &policy),
        Err(Batch::Complete(CompletionError::Target(_)))
    ));
    let forward_only = Policy {
        writable: &[span(0x20004, 2)],
        ..policy
    };
    assert!(matches!(
        check_map(3, &forward_only),
        Err(Batch::Complete(CompletionError::Entries(EntryErrors::Failed(v))))
            if matches!(v.as_slice(), [(1, Bad::Obligation(_))])
    ));
}
