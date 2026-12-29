//! R30xx Software Reference Manual, Appendix A (JAL, JALR, LW, SW, JR).
//! Track the writing instruction, including a store in a delay slot.
//! Distinct stores can write the same word and leave it unchanged on return.
use super::Rows;
use program_analysis::calls::{
    Callback, Contract, Function, Origin, Permit, Proof, WordContract,
    limits::Boundary,
    verify_psx_with_words,
    word_writes::{WordWrite, WriteError},
};
use psx_r3000a::{Instruction, decode_word};

const A: u32 = 0x100;
const B: u32 = 0x200;
const C: u32 = 0x300;
const D: u32 = 0x500;
const W: u32 = 0x700;
const V: u32 = 0x704;
const T: u32 = 0x708;
const U: u32 = 0x70c;
const TRACKED: &[u32] = &[T, W, V];

fn code(entry: u32, raw: &[u32]) -> Vec<(u32, Instruction)> {
    (entry..)
        .step_by(4)
        .zip(raw)
        .map(|(pc, &word)| (pc, decode_word(word, pc).unwrap()))
        .collect()
}

fn fixture(form: u32, slots: u32) -> Proof {
    const RET: u32 = 0x03e0_0008;
    const ZERO_W: u32 = 0xac00_0700;
    const ZERO_V: u32 = 0xac00_0704;
    const ZERO_T: u32 = 0xac00_0708;
    let a = code(
        A,
        &[
            0x27bd_fff8,
            0xafbf_0004, // reserve eight bytes, save ra
            0x0c00_0080,
            if slots & 1 != 0 { ZERO_V } else { 0 }, // JAL B
            0x0c00_0080,
            0, // same callee again
            0x8fbf_0004,
            0x27bd_0008, // restore ra and SP
            RET,
            if slots & 2 != 0 { ZERO_W } else { 0 },
        ],
    );
    let b = match form {
        0 => code(B, &[RET, 0]),
        1 => code(B, &[RET, ZERO_W]),
        // LW t1,W / SW zero,W / JR ra / SW t1,W. The delay of
        // the load expires before the return slot restores W.
        2 => code(B, &[0x8c09_0700, ZERO_W, RET, 0xac09_0700]),
        3 => vec![],
        4 => code(
            B,
            &[
                0x27bd_fff8,
                0xafbf_0004,
                0x8c19_0700,
                0, // LW t9,W / NOP
                0x1320_0003,
                0, // BEQ t9,zero,skip / NOP
                0x0320_f809,
                0, // JALR ra,t9 / NOP
                0x8fbf_0004,
                0x27bd_0008,
                RET,
                0,
            ],
        ),
        // JAL C (defined) or JAL D (assumed). Omitting grandchildren
        // loses either the write of T or the open boundary.
        5 | 6 => code(
            B,
            &[
                0x27bd_fff8,
                0xafbf_0004,
                if form == 5 { 0x0c00_00c0 } else { 0x0c00_0140 },
                0,
                0x8fbf_0004,
                0x27bd_0008,
                RET,
                0,
            ],
        ),
        _ => unreachable!(),
    };
    let c = code(C, &[RET, ZERO_T]);
    let callbacks = [Callback {
        site: B + 0x18,
        word: W,
        contract: Contract::default(),
        preserves: TRACKED,
    }];
    let body = Function::new(B, &b, Contract::default());
    let external = |entry| {
        Function::external(entry, Contract::default()).with_words(WordContract {
            preserves: TRACKED,
            ..Default::default()
        })
    };
    let callee = match form {
        2 => body.with_words(WordContract {
            preserves: &[W],
            ..Default::default()
        }),
        3 => external(B),
        4 => body.with_callbacks(&callbacks),
        _ => body,
    };
    let mut functions = vec![
        Function::new(C, &c, Contract::default()),
        callee,
        Function::new(A, &a, Contract::default()),
    ];
    if form == 6 {
        functions.push(external(D));
    }
    let verified = verify_psx_with_words(&functions, 8, &[], TRACKED, |store| match store.pc {
        0x10c => Permit::Word(V),
        0x124 | 0x204 | 0x20c => Permit::Word(W),
        0x304 => Permit::Word(T),
        _ => Permit::Reject,
    })
    .unwrap();
    if form == 2 {
        assert_eq!(
            verified.store(B + 4).unwrap().source,
            Some(Origin::Constant(0))
        );
        assert_eq!(
            verified.store(B + 12).unwrap().source,
            Some(Origin::Word(W))
        );
    }
    verified.graph
}

const QUERIES: [&[u32]; 6] = [&[W], &[V], &[T], &[U], &[W, V], &[T, T]];

// Prepare a proposal directly from the program, independently of both
// the graph's store list and any precomputed reachability information.
fn proposal(form: u32, slots: u32, root: u32) -> Vec<WordWrite> {
    let mut sites = Vec::new();
    let mut add = |entry, site, address| {
        sites.push(WordWrite {
            entry,
            site,
            address,
        })
    };
    if root == A {
        if slots & 1 != 0 {
            add(A, 0x10c, V);
        }
        if slots & 2 != 0 {
            add(A, 0x124, W);
        }
    }
    if (root == A || root == B) && (form == 1 || form == 2) {
        add(B, 0x204, W);
        if form == 2 {
            add(B, 0x20c, W);
        }
    }
    if root == C || form == 5 && matches!(root, A | B) {
        add(C, 0x304, T);
    }
    sites
}

// The Lean stream edits the first site. Also check every other position
// locally, since the same word can be written at more than one site.
fn challenges(
    p: &Proof,
    root: u32,
    sites: &[WordWrite],
    scope_error: Option<WriteError>,
) -> [u32; 6] {
    use WriteError::{Duplicate, Missing, Unexpected};
    let accepted =
        |xs: &[WordWrite], error: Option<WriteError>| match p.verify_word_writes(root, xs) {
            Ok(()) => 1,
            Err(e) => {
                assert_eq!(
                    Some(e),
                    scope_error.or(error),
                    "root {root:#x}, offer {xs:?}"
                );
                0
            }
        };
    let mut reverse = sites.to_vec();
    reverse.reverse();
    let mut edits = [0; 6];
    edits[0] = accepted(sites, None);
    edits[1] = accepted(&reverse, None);
    for (i, &site) in sites.iter().enumerate() {
        let mut changed = sites.to_vec();
        changed.remove(i);
        let omitted = accepted(&changed, Some(Missing(site)));
        let mut changed = sites.to_vec();
        changed.insert(0, site);
        let repeated = accepted(&changed, Some(Duplicate(site)));
        let wrong = WordWrite {
            address: if site.address == W { V } else { W },
            ..site
        };
        let mut changed = sites.to_vec();
        changed[i] = wrong;
        let replaced = accepted(&changed, Some(Unexpected(wrong)));
        if i == 0 {
            edits[2..5].copy_from_slice(&[omitted, repeated, replaced]);
        } else {
            assert_eq!([omitted, repeated, replaced], [0; 3]);
        }
        for forged in [
            WordWrite {
                entry: if site.entry == A { B } else { A },
                ..site
            },
            WordWrite {
                site: site.entry,
                ..site
            },
        ] {
            changed[i] = forged;
            assert_eq!(accepted(&changed, Some(Unexpected(forged))), 0);
        }
    }
    let extra = WordWrite {
        entry: C,
        site: 0x308,
        address: T,
    };
    let mut extended = sites.to_vec();
    extended.insert(0, extra);
    edits[5] = accepted(&extended, Some(Unexpected(extra)));
    // Duplication is a malformed proposal even when its site is also bogus.
    assert_eq!(accepted(&[extra, extra], Some(Duplicate(extra))), 0);
    // A genuine instruction in an unrelated definition is also extraneous.
    let other = WordWrite {
        site: 0x304,
        ..extra
    };
    if !sites.contains(&other) {
        extended[0] = other;
        assert_eq!(accepted(&extended, Some(Unexpected(other))), 0);
    }
    edits
}

fn observe(p: &Proof, root: u32, form: u32, offer: &[WordWrite]) -> Vec<u32> {
    use WriteError::*;
    let (status, writes, scope_error) = match p.word_writes(root) {
        Ok(writes) => (1, writes, None),
        Err(error) => {
            let status = match &error {
                UnknownRoot(r) if *r == root => 2,
                Open(Boundary::External(B)) if form == 3 => 3,
                Open(Boundary::External(D)) if form == 6 => 3,
                Open(Boundary::Callback {
                    caller: B,
                    site: 0x218,
                    word: W,
                }) => 4,
                e => panic!("unexpected scope error {e:?}"),
            };
            // Even an empty proposal requires a closed scope.
            assert_eq!(p.verify_word_writes(root, &[]), Err(error));
            (status, vec![], Some(error))
        }
    };
    let mut out = vec![status, writes.len() as u32];
    for s in writes {
        out.extend([s.entry, s.site, s.address]);
    }
    // Validate the scope, then the complete request, before reporting a
    // store. In particular, W may be written even when the last word is bad.
    assert_eq!(
        p.verify_words_untouched(root, &[]),
        scope_error.map_or(Ok(()), Err)
    );
    assert_eq!(
        p.verify_words_untouched(root, &[W, U]),
        Err(scope_error.unwrap_or(Untracked(U)))
    );
    assert_eq!(
        p.verify_words_untouched(root, &[W, V, W]),
        Err(scope_error.unwrap_or(DuplicateWord(W)))
    );
    for query in QUERIES {
        let allowed = match p.verify_words_untouched(root, query) {
            Ok(()) => 1,
            Err(e) if scope_error.is_some() => {
                assert_eq!(Some(e), scope_error);
                0
            }
            Err(Untracked(U)) if query == [U] => 0,
            Err(DuplicateWord(T)) if query == [T, T] => 0,
            Err(Written(write)) if query != [T, T] => {
                assert_eq!(
                    Some(&write),
                    offer.iter().find(|s| query.contains(&s.address))
                );
                0
            }
            Err(e) => panic!("unexpected untouched-word error {e:?} for {query:?}"),
        };
        out.push(allowed);
    }
    out.extend(challenges(p, root, offer, scope_error));
    out
}

pub(super) fn compare(rows: &mut Rows) {
    for form in 0..7 {
        for slots in 0..4 {
            let p = fixture(form, slots);
            for root in [A, B, C, 0x400] {
                let offer = proposal(form, slots, root);
                rows.check(
                    "word-writes",
                    &[form, slots, root],
                    observe(&p, root, form, &offer),
                );
            }
        }
    }
}
