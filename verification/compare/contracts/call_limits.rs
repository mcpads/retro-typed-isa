//! R30xx Software Reference Manual, Appendix A, JAL, JALR and LW.
//! Post-slot depths for three PSX definitions. An unrelated definition
//! calls a different external implementation. Two guarded JALR sites
//! can load the same callback word, with independent stack contracts.
use super::Rows;
use program_analysis::calls::{
    Call, Callback, CallbackCall, Contract, Function, Permit, Proof,
    limits::{Boundary, LimitCertificate, LimitError, StackReport, Target},
    verify_psx_with_words,
};
use psx_r3000a::{Instruction, decode_word};

const A: u32 = 0x1000;
const B: u32 = 0x2000;
const C: u32 = 0x3000;
const X: u32 = 0x4000;
const Y: u32 = 0x5000;
const WORD: u32 = 0x6000;
const FIRST: u32 = B + 0x18;
const SECOND: u32 = B + 0x34;

fn code(start: u32, words: &[&[u32]]) -> Vec<(u32, Instruction)> {
    words
        .iter()
        .copied()
        .flatten()
        .zip((start..).step_by(4))
        .map(|(&word, pc)| (pc, decode_word(word, pc).unwrap()))
        .collect()
}

fn fixture(form: u32) -> Proof {
    // R30xx JAL and JALR. Leave one delay instruction after each LW.
    // A and form 1 charge 8 bytes at PC+12 and 16 at PC+20. Only the
    // slot of the second JAL makes the additional 8 bytes live.
    let save = &[0x27bd_fff8, 0xafbf_0004]; // reserve 8 and save ra
    let grow = &[0x27bd_fff8];
    let callback = &[0x8c08_6000, 0, 0x1100_0003, 0, 0x0100_f809, 0];
    let ret24 = &[0x8fbf_0014, 0x27bd_0018, 0x03e0_0008, 0];
    let a = code(
        A,
        &[
            save,
            &[0, 0x0c00_0800, 0, 0x0c00_0800, 0x27bd_fff8], // JAL B twice
            &[0x8fbf_000c, 0x27bd_0010, 0x03e0_0008, 0],    // restore and JR ra
        ],
    );
    let b = match form {
        0 => code(B, &[&[0x27bd_ffe8, 0x03e0_0008, 0x27bd_0018]]),
        1 => code(
            B,
            &[
                save,
                &[0, 0x0c00_1000, 0, 0x0c00_1000, 0x27bd_fff8], // JAL X twice
                grow,
                ret24,
            ],
        ),
        // LW t0,WORD(zero), BEQ t0,zero,skip, JALR ra,t0.
        2 => code(B, &[save, callback, grow, callback, grow, ret24]),
        _ => unreachable!(),
    };
    let c = code(
        C,
        &[
            &[0x27bd_fffc, 0xafbf_0000, 0x0c00_1400, 0], // JAL Y at depth 4
            &[0x8fbf_0000, 0x27bd_0004, 0x03e0_0008, 0],
        ],
    );
    let callbacks = [FIRST, SECOND].map(|site| Callback {
        site,
        word: WORD,
        contract: Contract::default(),
        preserves: &[WORD],
    });
    let sites = if form == 2 { &callbacks[..] } else { &[] };
    let graph = verify_psx_with_words(
        &[
            Function::external(Y, Contract::default()),
            Function::new(B, &b, Contract::default()).with_callbacks(sites),
            Function::new(C, &c, Contract::default()),
            Function::external(X, Contract::default()),
            Function::new(A, &a, Contract::default()),
        ],
        4,
        &[],
        &[WORD],
        |_| Permit::Reject,
    )
    .unwrap()
    .graph;

    // Check every raw call site, including those outside a winning chain.
    let pair = |entry, target| {
        [(12, 8), (20, 16)].map(|(offset, depth)| Call {
            site: entry + offset,
            target,
            depth,
        })
    };
    assert_eq!(graph.calls(A).unwrap(), pair(A, B));
    assert_eq!(
        graph.calls(C).unwrap(),
        [Call {
            site: C + 8,
            target: Y,
            depth: 4
        }]
    );
    let calls = pair(B, X);
    let guarded = [(FIRST, 8), (SECOND, 16)].map(|(site, depth)| CallbackCall {
        site,
        word: WORD,
        depth,
    });
    assert_eq!(
        graph.calls(B).unwrap(),
        if form == 1 { &calls[..] } else { &[] }
    );
    assert_eq!(
        graph.callbacks(B).unwrap(),
        if form == 2 { &guarded[..] } else { &[] }
    );
    for (entry, local) in [(A, 16), (B, 24), (C, 4)] {
        assert_eq!(graph.stack(entry).unwrap().local(), local);
    }
    graph
}

fn budgets(form: u32, root: u32, extra: u32, edit: u32) -> Vec<(Boundary, u32)> {
    use Boundary::External;
    let callback = |caller, site, word| Boundary::Callback { caller, site, word };
    let mut table = match (root, form) {
        (C, _) => vec![(External(Y), extra)],
        (_, 0) => vec![],
        (_, 1) => vec![(External(X), extra)],
        (_, 2) => vec![
            (callback(B, FIRST, WORD), extra),
            (callback(B, SECOND, WORD), 0),
        ],
        _ => unreachable!(),
    };
    match edit {
        0 => {}
        1 | 2 if table.is_empty() => table.push((External(X), extra)),
        1 => {
            table.remove(0);
        }
        2 => table.push(table[0]),
        3 => table.push((External(if root == C { X } else { Y }), extra)),
        4 => table[0].0 = callback(B, FIRST, WORD + 4),
        5 => table[1].0 = table[0].0,
        6 => table[0].0 = callback(A, FIRST, WORD),
        7 => {
            // Make the deeper callback the only one with an allowance.
            table[0].1 = 0;
            table[1].1 = extra;
        }
        _ => unreachable!(),
    }
    table
}

// Follow the reported chain in the independently checked inventory.
// Every local site is charged once. The terminal is either its own
// local peak or a supplied bound on a particular open implementation.
fn witness(graph: &Proof, root: u32, table: &[(Boundary, u32)], report: &StackReport) -> u32 {
    use Target::{Assumed, Definition};
    assert_eq!(report.root(), root);
    assert_eq!(table.len(), report.assumptions().len());
    assert!(table.iter().all(|b| report.assumptions().contains(b)));
    let mut current = Definition(root);
    let mut total = 0u64;
    for step in report.chain() {
        assert_eq!(current, Definition(step.caller));
        let site = step.site;
        let depth = step.depth;
        match step.target {
            Definition(target) | Assumed(Boundary::External(target)) => {
                assert_eq!(
                    matches!(step.target, Definition(_)),
                    graph.stack(target).is_some()
                );
                assert!(graph.calls(step.caller).unwrap().contains(&Call {
                    site,
                    target,
                    depth
                }));
            }
            Assumed(Boundary::Callback {
                caller,
                site: owner,
                word,
            }) => {
                assert_eq!((caller, owner), (step.caller, site));
                assert!(graph.callbacks(caller).unwrap().contains(&CallbackCall {
                    site,
                    word,
                    depth
                }));
            }
        }
        total += u64::from(depth);
        current = step.target;
    }
    let end = match current {
        Definition(entry) => graph.stack(entry).unwrap().local(),
        Assumed(key) => table.iter().find(|(k, _)| *k == key).unwrap().1,
    };
    assert_eq!(report.terminal_peak(), end);
    u32::try_from(total + u64::from(end)).unwrap()
}

fn proposal(root: u32, a: u32, b: u32) -> LimitCertificate {
    let peaks = match root {
        A => [(A, a), (B, b)].into(),
        B => [(B, b)].into(),
        C => [(C, 4)].into(),
        _ => unreachable!(),
    };
    LimitCertificate { peaks }
}

fn observe(graph: &Proof, root: u32, limit: u32, table: &[(Boundary, u32)]) -> Vec<u32> {
    use LimitError::{Duplicate, Exceeded, Missing, Overflow, Unexpected};
    let report = match graph.verify_stack_limit(root, limit, table) {
        Err(Missing(_) | Duplicate(_) | Unexpected(_)) => {
            // Independently try a well-formed local table with zero
            // allowances. An inventory failure must take precedence.
            assert!(matches!(
                proposal(root, 40, 24).check(graph, root, limit, table),
                Err(Missing(_) | Duplicate(_) | Unexpected(_))
            ));
            return vec![0];
        }
        Err(Overflow { .. }) => {
            // If only the second callback is charged, modular arithmetic
            // would make 16 + FFFFFFF0h zero, leaving B at its local 24.
            // Otherwise B's depth-8 charge would reach FFFFFFF8h and
            // adding either suspended depth in A would wrap.
            let second_only = table.iter().any(|(key, extra)| {
                matches!(key, Boundary::Callback { site: SECOND, .. }) && *extra != 0
            });
            let wrapped = if second_only {
                proposal(root, 40, 24)
            } else {
                proposal(root, 16, 0xffff_fff8)
            };
            assert!(matches!(
                wrapped.check(graph, root, u32::MAX, table),
                Err(Overflow { .. })
            ));
            return vec![2];
        }
        Err(Exceeded { peak, limit: cap }) => {
            assert_eq!(cap, limit);
            let offer = graph
                .verify_stack_limit(root, u32::MAX, table)
                .unwrap()
                .certificate();
            assert_eq!(
                offer.check(graph, root, limit, table).unwrap_err(),
                Exceeded { peak, limit }
            );
            return vec![3, peak];
        }
        Err(e) => panic!("unexpected root rejection: {e:?}"),
        Ok(report) => report,
    };
    let cost = witness(graph, root, table, &report);
    let last = if root == C { C } else { B };
    let cert = report.certificate();
    let last_peak = cert.peaks[&last];
    assert_eq!(cert.peaks.len(), if root == A { 2 } else { 1 });
    assert_eq!(cert.peaks[&root], report.peak());
    let check = |claim: &LimitCertificate| match claim.check(graph, root, limit, table) {
        Ok(rebuilt) => {
            assert_eq!(rebuilt.peak(), report.peak());
            assert_eq!(witness(graph, root, table, &rebuilt), cost);
            1
        }
        Err(
            LimitError::MissingPeak(_)
            | LimitError::WrongPeak { .. }
            | LimitError::UnexpectedPeak(_),
        ) => 0,
        Err(e) => panic!("unexpected claim rejection: {e:?}"),
    };
    let mut edited = cert.clone();
    edited.peaks.remove(&last);
    let missing = check(&edited);
    edited.peaks.insert(last, last_peak - 1);
    let low = check(&edited);
    edited.peaks.insert(last, last_peak + 1);
    let high = check(&edited);
    edited.peaks.insert(last, last_peak);
    edited.peaks.insert(X, 0);
    vec![
        1,
        report.peak(),
        cost,
        check(&cert),
        missing,
        low,
        high,
        check(&edited),
        last_peak,
    ]
}

pub(super) fn compare(rows: &mut Rows) {
    for form in 0..3 {
        let graph = fixture(form);
        for (id, root) in [A, B, C].into_iter().enumerate() {
            let edits = if form == 2 && root != C { 8 } else { 4 };
            for extra in [0, 8, 32, 0xffff_fff0] {
                for limit in [39, 40, 80, u32::MAX] {
                    for edit in 0..edits {
                        let mut table = budgets(form, root, extra, edit);
                        let result = observe(&graph, root, limit, &table);
                        if matches!(edit, 0 | 7) && table.len() == 2 {
                            // The two callbacks share the word but the
                            // budget follows its site, in either order.
                            table.reverse();
                            assert_eq!(observe(&graph, root, limit, &table), result);
                        }
                        rows.check("call-limit", &[form, id as u32, extra, limit, edit], result);
                    }
                }
            }
        }
    }
}
