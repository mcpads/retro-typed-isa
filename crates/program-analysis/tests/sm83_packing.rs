//! Bit-level relations on an independently checked stack frame.
use program_analysis::calls::sm83::{Call, Contract, PackedWord, PackingError, Proof, verify};
use sm83::{
    AluOperation::{And, Or},
    ByteOperand::{A, B, C, IndirectHl},
    Condition::Nz,
    IndirectAddress,
    Instruction::{self as I, *},
    Register16::{De, Hl},
    RotateShiftOperation::{Rlc, Swap},
    StackRegister as S,
};
use std::ops::Range;

const INPUT: [PackedWord; 2] = [
    PackedWord {
        push: 0,
        register: S::Bc,
        bits: 4,
    },
    PackedWord {
        push: 1,
        register: S::Hl,
        bits: 4,
    },
];
const TWO: [I; 2] = [Push(S::Bc), Push(S::Hl)];
const PACK: [I; 11] = [
    LoadHlFromSpPlus(2),
    Load8(A, IndirectHl),
    AluImmediate(And, 15),
    Load8(B, A),
    LoadHlFromSpPlus(0),
    Load8(A, IndirectHl),
    AluImmediate(And, 15),
    RotateShift(Swap, A),
    Alu8(Or, B),
    LoadIndirectFromA(IndirectAddress::De),
    Increment16(De),
];

fn program(prefix: &[I], pack: &[I], calls: &[Call]) -> (Proof, Range<u16>) {
    let len = |i: &I| i.encoded_len() as u16;
    let start = prefix.iter().map(len).sum::<u16>();
    let end = start + pack.iter().map(len).sum::<u16>();
    let mut code = Vec::new();
    let mut pc = 0;
    for &i in prefix
        .iter()
        .chain(pack)
        .chain(&[Pop(S::Hl), Pop(S::Bc), Return])
    {
        code.push((pc, i));
        pc += len(&i);
    }
    let proof = verify(
        &code,
        0,
        &Contract {
            stack_bytes: 2,
            return_offset: Some(0),
            calls,
            ..Default::default()
        },
        |_, _| true,
    )
    .unwrap();
    (proof, start..end)
}

fn check(pack: &[I]) -> Result<(), PackingError> {
    let (proof, region) = program(&TWO, pack, &[]);
    proof.verify_word_packing(region, &INPUT)
}

#[test]
fn masks_or_and_swaps_prove_bits_instead_of_matching_an_instruction_template() {
    check(&PACK).unwrap();
    let mut other = PACK.to_vec();
    // Extra register moves and repeated ORs of the same bits preserve equality.
    other.splice(3..4, [Load8(C, A), Load8(B, C), Alu8(Or, B)]);
    other.splice(11..11, [Alu8(Or, B), Nop]);
    check(&other).unwrap();
    for (i, op, bit) in [
        (0, LoadHlFromSpPlus(3), 0),
        (2, AluImmediate(And, 31), 4), // an extra input, even above the requested width
        (6, AluImmediate(And, 14), 4),
        (6, AluImmediate(And, 31), 0),
        (8, Alu8(Or, A), 0),
    ] {
        let mut ops = PACK;
        ops[i] = op;
        assert!(matches!(check(&ops), Err(PackingError::Bit(_, 0, bad, _, _)) if bad == bit));
    }
}

#[test]
fn successive_bytes_of_one_word_come_from_low_then_high() {
    let mut ops = vec![
        LoadHlFromSpPlus(2),
        Load8(A, IndirectHl),
        LoadIndirectFromA(IndirectAddress::De),
        Increment16(De),
        Increment16(Hl),
        Load8(A, IndirectHl),
        LoadIndirectFromA(IndirectAddress::De),
        Increment16(De),
    ];
    let word = [PackedWord {
        bits: 16,
        ..INPUT[0]
    }];
    let (proof, region) = program(&TWO, &ops, &[]);
    proof.verify_word_packing(region, &word).unwrap();
    ops[4] = Nop;
    let (proof, region) = program(&TWO, &ops, &[]);
    assert!(matches!(
        proof.verify_word_packing(region, &word),
        Err(PackingError::Bit(_, 1, 0, 3, 0))
    ));
}

#[test]
fn declaration_requires_distinct_live_words_and_a_whole_number_of_bytes() {
    let (proof, region) = program(&TWO, &PACK, &[]);
    for spec in [
        vec![],
        vec![INPUT[0]],
        vec![INPUT[0], INPUT[0]],
        vec![
            PackedWord {
                register: S::De,
                ..INPUT[0]
            },
            INPUT[1],
        ],
        vec![
            PackedWord {
                bits: 0,
                ..INPUT[0]
            },
            INPUT[1],
        ],
        vec![
            PackedWord {
                bits: 20,
                ..INPUT[0]
            },
            INPUT[1],
        ],
        vec![
            PackedWord {
                push: 2,
                ..INPUT[0]
            },
            INPUT[1],
        ],
    ] {
        assert!(matches!(
            proof.verify_word_packing(region.clone(), &spec),
            Err(PackingError::Invalid(..))
        ));
    }
    assert!(matches!(
        proof.verify_word_packing(region, &[INPUT[1], INPUT[0]]),
        Err(PackingError::Bit(..))
    ));
}

#[test]
fn overwrites_calls_replacements_and_conflicting_pushes_end_the_evidence() {
    for suffix in [
        vec![LoadHlFromSpPlus(3), Load8(IndirectHl, A)], // even the unused high byte
        vec![Pop(S::Bc), Push(S::Hl)],
        vec![JumpIf(Nz, 7), Pop(S::Bc), Push(S::Hl)],
    ] {
        let (proof, region) = program(&[TWO.to_vec(), suffix].concat(), &PACK, &[]);
        assert!(matches!(
            proof.verify_word_packing(region, &INPUT),
            Err(PackingError::Invalid(_, "packed word is not live"))
        ));
    }
    for stack_results in [0, 1] {
        let (proof, region) = program(
            &[TWO[0], TWO[1], I::Call(0x100)],
            &PACK,
            &[Call {
                site: 2,
                target: 0x100,
                stack_results,
            }],
        );
        assert_eq!(
            proof.verify_word_packing(region, &INPUT).is_ok(),
            stack_results == 0
        );
    }
}

#[test]
fn cursor_stores_and_inputs_are_exact_and_the_interval_has_one_entry() {
    for (i, op) in [
        (0, Nop),
        (1, Load8(A, C)),
        (7, RotateShift(Rlc, A)),
        (10, LoadIndirectFromA(IndirectAddress::De)),
        (9, Nop),
        (10, Nop),
        (10, Decrement16(De)),
    ] {
        let mut ops = PACK;
        ops[i] = op;
        let result = check(&ops);
        assert!(
            matches!(result, Err(PackingError::Invalid(..))),
            "{i}: {result:?}"
        );
    }
    let (proof, region) = program(&[TWO[0], TWO[1], JumpIf(Nz, 10)], &PACK, &[]);
    assert!(matches!(
        proof.verify_word_packing(region, &INPUT),
        Err(PackingError::Interval(_))
    ));
}
