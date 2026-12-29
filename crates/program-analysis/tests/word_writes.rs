//! Call-boundary postconditions, memory access permissions and actual
//! tracked write sites are independent obligations.
use program_analysis::calls::{
    Callback, Contract, Function, Permit, WordContract,
    limits::Boundary,
    verify_psx, verify_psx_with_words,
    word_writes::{WordWrite, WriteError as E},
};
use psx_r3000a::{Instruction, decode_word};

const A: u32 = 0x100;
const B: u32 = 0x200;
const C: u32 = 0x300;
const X: u32 = 0x500;
const Y: u32 = 0x504;
const RET: u32 = 0x03e0_0008;

fn code(entry: u32, words: &[u32]) -> Vec<(u32, Instruction)> {
    (entry..)
        .step_by(4)
        .zip(words)
        .map(|(pc, &w)| (pc, decode_word(w, pc).unwrap()))
        .collect()
}

fn root() -> Vec<(u32, Instruction)> {
    // Reserve 8 bytes, save ra, JAL B with a store to Y, reload ra, release and return.
    code(
        A,
        &[
            0x27bd_fff8,
            0xafbf_0004,
            0x0c00_0080,
            0xac00_0504,
            0x8fbf_0004,
            0x27bd_0008,
            RET,
            0,
        ],
    )
}

fn event(entry: u32, site: u32, address: u32) -> WordWrite {
    WordWrite {
        entry,
        site,
        address,
    }
}

#[test]
fn a_preserved_value_has_two_stores_and_the_caller_has_a_third() {
    let a = root();
    // LW t1,X / SW zero,X / JR ra / SW t1,X
    let b = code(B, &[0x8c09_0500, 0xac00_0500, RET, 0xac09_0500]);
    let c = code(C, &[RET, 0xac00_0504]);
    let leaf = Function::new(B, &b, Contract::default()).with_words(WordContract {
        preserves: &[X, Y],
        ..Default::default()
    });
    let graph = verify_psx_with_words(
        &[
            Function::new(C, &c, Contract::default()),
            leaf,
            Function::new(A, &a, Contract::default()),
        ],
        8,
        &[],
        &[Y, X],
        |store| {
            Permit::Word(if matches!(store.pc, 0x10c | 0x304) {
                Y
            } else {
                X
            })
        },
    )
    .unwrap()
    .graph;
    let [first, clear, restore, detached] = [
        event(A, A + 12, Y),
        event(B, B + 4, X),
        event(B, B + 12, X),
        event(C, C + 4, Y),
    ];
    assert_eq!(graph.word_writes(A).unwrap(), [first, clear, restore]);
    assert_eq!(graph.word_writes(B).unwrap(), [clear, restore]);
    assert_eq!(graph.word_writes(C).unwrap(), [detached]);
    graph
        .verify_word_writes(A, &[restore, clear, first])
        .unwrap();
    assert_eq!(
        graph.verify_word_writes(A, &[clear, first]),
        Err(E::Missing(restore))
    );
    assert_eq!(
        graph.verify_word_writes(A, &[clear, first, restore, first]),
        Err(E::Duplicate(first))
    );
    for forged in [
        detached,
        event(A, B + 4, X),
        event(B, B + 8, X),
        event(B, B + 4, Y),
    ] {
        assert_eq!(
            graph.verify_word_writes(A, &[first, clear, restore, forged]),
            Err(E::Unexpected(forged))
        );
    }
    graph.verify_words_untouched(B, &[Y]).unwrap();
    assert_eq!(
        graph.verify_words_untouched(A, &[X]),
        Err(E::Written(clear))
    );
    assert_eq!(
        graph.verify_words_untouched(B, &[Y, Y]),
        Err(E::DuplicateWord(Y))
    );
    assert_eq!(
        graph.verify_words_untouched(B, &[0x508]),
        Err(E::Untracked(0x508))
    );
    assert_eq!(graph.word_writes(A + 4), Err(E::UnknownRoot(A + 4)));
}

#[test]
fn external_and_callback_preservation_cannot_close_the_write_inventory() {
    let a = root();
    let b = code(
        B,
        &[
            0x27bd_fff8,
            0xafbf_0004,
            0x8c19_0500,
            0, // save ra / LW t9,X / NOP
            0x1320_0003,
            0,
            0x0320_f809,
            0, // BEQ t9,zero,skip / JALR ra,t9
            0x8fbf_0004,
            0x27bd_0008,
            RET,
            0,
        ],
    );
    let c = code(C, &[RET, 0]);
    let callbacks = [Callback {
        site: B + 24,
        word: X,
        contract: Contract::default(),
        preserves: &[X, Y],
    }];
    let leaf = Function::new(B, &b, Contract::default()).with_callbacks(&callbacks);
    let external = Function::external(B, Contract::default()).with_words(WordContract {
        preserves: &[X, Y],
        ..Default::default()
    });
    for (target, boundary) in [
        (external, Boundary::External(B)),
        (
            leaf,
            Boundary::Callback {
                caller: B,
                site: B + 24,
                word: X,
            },
        ),
    ] {
        let proof = verify_psx_with_words(
            &[
                Function::new(A, &a, Contract::default()),
                target,
                Function::new(C, &c, Contract::default()),
            ],
            8,
            &[],
            &[X, Y],
            |_| Permit::Word(Y),
        )
        .unwrap()
        .graph;
        assert_eq!(proof.word_writes(A), Err(E::Open(boundary)));
        assert_eq!(proof.verify_word_writes(A, &[]), Err(E::Open(boundary)));
        assert_eq!(
            proof.verify_words_untouched(A, &[X]),
            Err(E::Open(boundary))
        );
        assert!(proof.word_writes(C).unwrap().is_empty());
        proof.verify_words_untouched(C, &[X, Y]).unwrap();
    }
}

#[test]
fn tracking_is_explicit_and_disjoint_stores_remain_a_caller_assumption() {
    let body = code(A, &[RET, 0xac80_0000]); // SW zero,0(a0) through an unknown base
    let functions = [Function::new(A, &body, Contract::default())];
    let plain = verify_psx(&functions, 8, |_| true).unwrap();
    assert_eq!(plain.word_writes(A), Err(E::NoTracking));
    assert_eq!(plain.verify_word_writes(A, &[]), Err(E::NoTracking));
    assert_eq!(plain.verify_words_untouched(A, &[]), Err(E::NoTracking));
    let explicit = verify_psx_with_words(&functions, 8, &[], &[X], |_| Permit::Disjoint)
        .unwrap()
        .graph;
    explicit.verify_words_untouched(A, &[X]).unwrap();
    assert!(explicit.word_writes(A).unwrap().is_empty());
    let known = code(A, &[RET, 0xa000_0503]); // SB into the last byte of X
    assert!(
        verify_psx_with_words(
            &[Function::new(A, &known, Contract::default())],
            8,
            &[],
            &[X],
            |_| Permit::Disjoint
        )
        .is_err()
    );
}
