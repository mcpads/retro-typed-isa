use program_analysis::{
    ByteSpan,
    calls::sm83::{Contract, GuardError, PaddedWords, Proof, verify},
    routines::sm83::{Scan, WordStep},
};
use sm83::{
    AluOperation::Cp,
    ByteOperand::{A, B, C, D, E, IndirectHl},
    ByteRegister,
    Condition::{self, Nc, Nz, Z},
    IndirectAddress, Instruction as I,
    Instruction::*,
    Register16::Hl,
    StackRegister::Af,
};
use std::cell::RefCell;

fn proof(ops: &[(u16, I)]) -> Proof {
    verify(
        ops,
        ops[0].0,
        &Contract {
            stack_bytes: 2,
            return_offset: Some(0),
            ..Default::default()
        },
        |_, _| false,
    )
    .unwrap()
}

// The first jump still tests the high byte. At the join at 17 the low
// values that can arrive depend on which high byte took the earlier jump.
const ROUTES: [(u16, I); 12] = [
    (0, AluImmediate(Cp, 2)),
    (2, Load8(A, E)),
    (3, JumpIf(Z, 13)),
    (6, AluImmediate(Cp, 3)),
    (8, JumpRelativeIf(Condition::C, 12)),
    (10, Jump(17)),
    (13, AluImmediate(Cp, 3)),
    (15, JumpRelativeIf(Nc, 5)),
    (17, AluImmediate(Cp, 7)),
    (19, JumpRelativeIf(Nc, 1)),
    (21, Return),
    (22, Return),
];

fn expected(w: u16) -> u16 {
    let [hi, lo] = w.to_be_bytes();
    if lo < 7 && ((hi == 2) == (lo < 3)) {
        21
    } else {
        22
    }
}

#[test]
fn joins_keep_pairs_correlated_and_cover_each_word_once() {
    let p = proof(&ROUTES);
    let seen = RefCell::new(vec![false; 65536]);
    p.verify_word_routes(0..21, ByteRegister::E, |w| {
        assert!(!std::mem::replace(
            &mut seen.borrow_mut()[usize::from(w)],
            true
        ));
        expected(w)
    })
    .unwrap();
    assert!(seen.into_inner().into_iter().all(|b| b));
    for word in [0, 3, 0x200, 0x202, 0x203, 0x2ff, 0xffff] {
        let got = expected(word);
        let want = if got == 21 { 22 } else { 21 };
        let err = p
            .verify_word_routes(0..21, ByteRegister::E, |w| {
                if w == word { want } else { expected(w) }
            })
            .unwrap_err();
        assert!(matches!(err, GuardError::WordRoute(_, w, a, b) if (w,a,b) == (word,want,got)));
    }
}

#[test]
fn the_word_test_needs_distinct_inputs_local_flags_and_forward_edges() {
    for (i, op) in [
        (0, Load8Immediate(B, 0)),
        (1, Load8(E, A)),
        (1, Load8(A, B)),
        (1, Increment8(E)),
        (4, JumpRelativeIf(Condition::C, -10)),
        (7, JumpRelativeIf(Nc, -2)),
    ] {
        let mut code = ROUTES;
        code[i].1 = op;
        let p = proof(&code);
        assert!(
            matches!(
                p.verify_word_routes(0..21, ByteRegister::E, expected),
                Err(GuardError::Invalid(..))
            ),
            "{op:?}"
        );
    }
    let p = proof(&ROUTES);
    assert!(
        p.verify_word_routes(0..21, ByteRegister::A, expected)
            .is_err()
    );
    assert!(matches!(
        p.verify_word_routes(6..21, ByteRegister::E, expected),
        Err(GuardError::Invalid(3, _))
    ));
}

// A distinct high and low padding byte exposes byte-order mistakes.
const SCAN: [(u16, I); 29] = [
    (0, Load16Immediate(Hl, 0xc200)),
    (3, Load8Immediate(B, 4)),
    (5, Load8Immediate(D, 0)),
    (7, LoadAFromIndirect(IndirectAddress::HlIncrement)),
    (8, Load8(E, A)),
    (9, Load8(A, IndirectHl)),
    (10, Push(Af)),
    (11, Load8(A, D)),
    (12, Alu8(Cp, C)),
    (13, JumpRelativeIf(Condition::C, 12)),
    (15, Pop(Af)),
    (16, AluImmediate(Cp, 0xff)),
    (18, JumpRelativeIf(Nz, 23)),
    (20, Load8(A, E)),
    (21, AluImmediate(Cp, 1)),
    (23, JumpRelativeIf(Nz, 18)),
    (25, JumpRelative(10)),
    (27, Pop(Af)),
    (28, AluImmediate(Cp, 1)),
    (30, JumpRelativeIf(Nz, 11)),
    (32, Load8(A, E)),
    (33, AluImmediate(Cp, 0xaa)),
    (35, JumpRelativeIf(Nc, 6)),
    (37, Increment16(Hl)),
    (38, Increment8(D)),
    (39, Decrement8(B)),
    (40, JumpRelativeIf(Nz, -35)),
    (42, Return),
    (43, Return),
];

fn scan() -> PaddedWords {
    PaddedWords {
        source: ByteSpan::new(0xc200, 8).unwrap(),
        padding: 0xff01,
        advance: 37,
        reject: 43,
    }
}

fn valid(w: u16) -> bool {
    (0x100..=0x1a9).contains(&w)
}

#[test]
fn the_caller_can_choose_the_registers_and_both_word_domains() {
    // This format has two permissible tail words and stores the used
    // length in E. The low byte is kept in B across the index test.
    let mut ops = SCAN;
    ops[1].1 = Load8Immediate(C, 0);
    ops[2].1 = Load8Immediate(D, 4);
    ops[4].1 = Load8(B, A);
    ops[7].1 = Load8(A, C);
    ops[8].1 = Alu8(Cp, E);
    ops[13].1 = Load8(A, B);
    ops[14].1 = AluImmediate(Cp, 2);
    ops[15].1 = JumpRelativeIf(Nc, 18);
    ops[20].1 = Load8(A, B);
    ops[24].1 = Increment8(C);
    ops[25].1 = Decrement8(D);
    let policy = Scan {
        source: scan().source,
        remaining: ByteRegister::D,
        length: ByteRegister::E,
        reject: 43,
    };
    let step = WordStep {
        index: ByteRegister::C,
        low: ByteRegister::B,
        advance: 37,
    };
    let p = proof(&ops);
    let tail = |w| matches!(w, 0xff00 | 0xff01);
    policy.verify_words(&p, 0..42, step, valid, tail).unwrap();
    assert_eq!(
        policy.verify_words(&p, 0..42, step, valid, |w| w == 0xff01),
        Err(GuardError::WordRoute(25, 0xff00, 43, 37))
    );
    assert!(p.verify_padded_words(0..42, scan(), valid).is_err());
    ops[20].1 = Load8(A, E);
    assert!(
        policy
            .verify_words(&proof(&ops), 0..42, step, valid, tail)
            .is_err()
    );
}

#[test]
fn word_loop_tests_the_remaining_count_after_advancing_both_cursors() {
    // The index, count and cursor are initialized exactly once in any order.
    let mut ops = SCAN;
    ops[..3].copy_from_slice(&[
        (0, Load8Immediate(D, 0)),
        (2, Load16Immediate(Hl, 0xc200)),
        (5, Load8Immediate(B, 4)),
    ]);
    ops[23].1 = Increment8(D);
    ops[24].1 = Decrement8(B);
    ops[25].1 = Increment16(Hl);
    proof(&ops)
        .verify_padded_words(0..42, scan(), valid)
        .unwrap();

    // Same registers and same final values, but Z now comes from the index.
    ops[23].1 = Decrement8(B);
    ops[24].1 = Increment8(D);
    assert!(matches!(
        proof(&ops).verify_padded_words(0..42, scan(), valid),
        Err(GuardError::Invalid(..))
    ));
}

#[test]
fn word_scan_proves_both_arms_and_reports_the_off_by_one() {
    let p = proof(&SCAN);
    p.verify_padded_words(0..42, scan(), valid).unwrap();
    assert_eq!(
        p.verify_padded_words(0..42, scan(), |w| valid(w) || w == 0x1aa),
        Err(GuardError::WordRoute(35, 0x1aa, 37, 43))
    );
    assert_eq!(
        p.verify_padded_words(
            0..42,
            PaddedWords {
                padding: 0xff02,
                ..scan()
            },
            valid
        ),
        Err(GuardError::WordRoute(23, 0xff02, 37, 43))
    );
}

#[test]
fn every_slot_uses_the_declared_source_length_and_exit_policy() {
    for (i, op) in [
        (0, Load16Immediate(Hl, 0xc201)),
        (1, Load8Immediate(B, 3)),
        (2, Load8Immediate(D, 1)),
        (3, Load8(A, IndirectHl)),
        (4, Load8(B, A)),
        (5, LoadAFromIndirect(IndirectAddress::HlIncrement)),
        (7, Load8(A, B)),
        (8, Alu8(Cp, D)),
        (9, JumpRelativeIf(Nc, 12)),
        (11, AluImmediate(Cp, 1)),
        (14, AluImmediate(Cp, 2)),
        (16, JumpRelative(15)), // skip remaining slots
        (21, AluImmediate(Cp, 0xab)),
        (23, Nop),
        (24, Increment8(C)),
        (25, Decrement8(D)),
        (26, JumpRelativeIf(Z, -35)),
        (26, JumpRelativeIf(Nz, -34)),
    ] {
        let mut code = SCAN;
        code[i].1 = op;
        assert!(
            proof(&code)
                .verify_padded_words(0..42, scan(), valid)
                .is_err(),
            "{op:?}"
        );
    }
    let p = proof(&SCAN);
    for (base, bytes) in [(0xc200, 7), (0xc200, 512), (0xfff8, 8), (0x1c200, 8)] {
        let source = ByteSpan::new(base, bytes).unwrap();
        assert!(
            p.verify_padded_words(0..42, PaddedWords { source, ..scan() }, valid)
                .is_err()
        );
    }
    for (advance, reject) in [(36, 43), (37, 37), (37, 42), (37, 45), (42, 43)] {
        assert!(
            p.verify_padded_words(
                0..42,
                PaddedWords {
                    advance,
                    reject,
                    ..scan()
                },
                valid
            )
            .is_err()
        );
    }
}
