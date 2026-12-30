//! EE Core Instruction Set Manual v6.0, pp. 66–68, 71, 79, 98, 116,
//! 141, 287 and the MOVZ / PADDW operation tables.
use program_analysis::{
    ReadyError,
    calls::wide::{Contract, Error, Function, Output, R5900Error, Violation, verify_r5900},
};
use r5900::{GeneralRegister as R, Instruction, decode_word};
use typed_isa_core::PathError;

const ROOT: u32 = 0x8000_1000;
const CHILD: u32 = 0x8000_2000;
const JR: u32 = 0x03e0_0008;
const JAL: u32 = 0x0c00_0800;
const ENTER: u32 = 0x27bd_fff0;
const LEAVE: u32 = 0x27bd_0010;
const SAVE: u32 = 0xffbf_0008;
const RESTORE: u32 = 0xdfbf_0008;
const SQ: u32 = 0x7fb0_0000;
const LQ: u32 = 0x7bb0_0000;
const BOTH: Contract<'_, R> = Contract {
    requires: &[],
    word_inputs: &[],
    stack_arguments: 0,
    preserves: &[R::S0],
    preserves_upper: &[R::S0],
    returns: &[],
};

fn code(words: &[u32]) -> Vec<(u32, Instruction)> {
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let pc = ROOT + 4 * i as u32;
            (pc, decode_word(*w, pc).unwrap())
        })
        .collect()
}

fn leaf(words: &[u32], contract: Contract<'_, R>, alignment: u32) -> Result<(), R5900Error> {
    let body = code(words);
    verify_r5900(&[Function::new(ROOT, &body, contract)], alignment).map(|_| ())
}

fn rejected(err: R5900Error, index: usize, want: Violation<u32, R>) {
    match err {
        Error::Path {
            entry,
            source: PathError::Rejected(i, ReadyError::Policy(got)),
        } => {
            assert_eq!((entry, i, got), (ROOT, index, want));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn containing_quadword_is_selected_after_adding_the_displacement() {
    // Entry SP is divisible by 16. The live frame starts at entry - 24.
    // sp+15 selects [entry - 16, entry). sp+7 would touch freed space.
    let words = |imm| [0x67bd_ffe8, SQ | imm, 0x7000_8008, LQ | 8, JR, 0x67bd_0018];
    leaf(&words(15), BOTH, 16).unwrap();
    rejected(leaf(&words(7), BOTH, 16).unwrap_err(), 1, Violation::Stack);
    rejected(leaf(&words(15), BOTH, 8).unwrap_err(), 1, Violation::Stack);
    rejected(leaf(&words(24), BOTH, 16).unwrap_err(), 1, Violation::Stack);
}

#[test]
fn each_half_has_its_own_bytes_and_preservation_obligation() {
    let words = |off: u32| [ENTER, SQ, 0xa3a0_0000 | off, LQ, JR, LEAVE]; // SB zero,off(sp)
    for off in [0, 7] {
        rejected(
            leaf(&words(off), BOTH, 16).unwrap_err(),
            5,
            Violation::Register(R::S0),
        );
        leaf(
            &words(off),
            Contract {
                preserves: &[],
                ..BOTH
            },
            16,
        )
        .unwrap();
    }
    for off in [8, 15] {
        rejected(
            leaf(&words(off), BOTH, 16).unwrap_err(),
            5,
            Violation::Upper(R::S0),
        );
        leaf(
            &words(off),
            Contract {
                preserves_upper: &[],
                ..BOTH
            },
            16,
        )
        .unwrap();
    }
}

#[test]
fn scalar_and_conditional_writes_do_not_cover_the_packed_upper_half() {
    let high = Contract {
        preserves: &[],
        ..BOTH
    };
    for op in [0x3410_0001, 0x0085_800a] {
        // ORI s0,zero,1 and MOVZ s0,a0,a1
        leaf(&[JR, op], high, 16).unwrap();
        rejected(
            leaf(&[JR, op], BOTH, 16).unwrap_err(),
            1,
            Violation::Register(R::S0),
        );
    }
    // PADDW s0,zero,zero defines all 128 bits. LD can recover only 64.
    let packed = [ENTER, SQ, 0x7000_8008, 0xdfb0_0000, JR, LEAVE];
    rejected(
        leaf(&packed, BOTH, 16).unwrap_err(),
        5,
        Violation::Upper(R::S0),
    );
    leaf(
        &packed,
        Contract {
            preserves_upper: &[],
            ..BOTH
        },
        16,
    )
    .unwrap();
}

#[test]
fn word_save_may_prove_jr_without_proving_full_scalar_preservation() {
    for load in [0x8fbf_0008, 0x9fbf_0008] {
        // LW and LWU
        let words = [ENTER, 0xafbf_0008, 0x341f_0000, load, JR, LEAVE];
        leaf(&words, Contract::default(), 16).unwrap();
        let claim = Contract {
            preserves: &[R::RA],
            ..Default::default()
        };
        rejected(
            leaf(&words, claim, 16).unwrap_err(),
            5,
            Violation::Register(R::RA),
        );
        let word = Contract {
            word_inputs: &[R::RA],
            ..claim
        };
        assert_eq!(leaf(&words, word, 16).is_ok(), load == 0x8fbf_0008);
    }
    let wrong = [ENTER, 0xafa4_0008, 0x8fbf_0008, JR, LEAVE];
    rejected(
        leaf(&wrong, Contract::default(), 16).unwrap_err(),
        3,
        Violation::Link,
    );
}

#[test]
fn ee_jalr_samples_low_word_and_its_slot_sees_a_zero_extended_link() {
    let body = code(&[ENTER, SAVE, 0x0320_f809, 0x03e0_2025, RESTORE, JR, LEAVE]);
    let source = 0x1234_5678_8000_2000;
    let root = Contract {
        requires: &[(R::T9, source..=source)],
        ..Default::default()
    };
    let run = |dest, link| {
        verify_r5900(
            &[
                Function::new(ROOT, &body, root).with_indirect_calls(&[(ROOT + 8, dest)]),
                Function::external(
                    dest,
                    Contract {
                        requires: &[(R::A0, link..=link)],
                        ..Default::default()
                    },
                ),
            ],
            16,
        )
    };
    run(CHILD, 0x8000_1010).unwrap();
    rejected(
        run(CHILD, 0xffff_ffff_8000_1010).unwrap_err(),
        3,
        Violation::Register(R::A0),
    );
    rejected(
        run(CHILD + 4, 0x8000_1010).unwrap_err(),
        2,
        Violation::Indirect(ROOT + 8),
    );
}

#[test]
fn call_slot_adjustment_calculates_available_and_private_bytes() {
    let body = code(&[ENTER, SAVE, JAL, 0x67bd_fff0, 0xdfbf_0018, JR, 0x67bd_0020]);
    let check = |lent| {
        verify_r5900(
            &[
                Function::new(ROOT, &body, Contract::default()),
                Function::external(
                    CHILD,
                    Contract {
                        stack_arguments: lent,
                        ..Default::default()
                    },
                ),
            ],
            16,
        )
    };
    let proof = check(24).unwrap();
    assert_eq!(proof.calls(ROOT).unwrap()[0].depth, 32);
    assert_eq!(proof.stack(ROOT).unwrap().bound(), None);
    rejected(check(25).unwrap_err(), 5, Violation::Link);
    rejected(check(33).unwrap_err(), 3, Violation::Stack);
}

#[test]
fn a_likely_slot_is_not_evidence_for_the_skipped_arm() {
    // BEQL a0,zero,+2. Only the taken path sets v0 to 7 in the slot.
    let run = |other, bounds| {
        leaf(
            &[0x5080_0002, 0x3402_0007, other, JR, 0],
            Contract {
                returns: &[(R::V0, Output::Range(bounds))],
                ..Default::default()
            },
            16,
        )
    };
    run(0x3402_0007, 7..=7).unwrap();
    assert!(run(0, 7..=7).is_err());
    assert!(run(0x3402_0008, 7..=7).is_err());
    run(0x3402_0008, 7..=8).unwrap();
}

#[test]
fn a_word_and_a_doubleword_path_share_only_the_return_address() {
    // Both paths spill r31 at the same SP. LW on the taken path preserves
    // its low 32 bits. LD on the other path preserves all of them.
    let body = [ENTER, SAVE, 0x5080_0002, 0x8fbf_0008, RESTORE, JR, LEAVE];
    leaf(&body, Contract::default(), 16).unwrap();
    assert!(
        leaf(
            &body,
            Contract {
                preserves: &[R::RA],
                ..Default::default()
            },
            16
        )
        .is_err()
    );
}

#[test]
fn invalid_interfaces_and_unsupported_transfers_fail_closed() {
    for invalid in [
        Contract {
            preserves: &[R::ZERO],
            ..Default::default()
        },
        Contract {
            preserves_upper: &[R::S0, R::S0],
            ..Default::default()
        },
        Contract {
            requires: &[(R::A0, 1..=3)],
            word_inputs: &[R::A0],
            ..Default::default()
        },
        Contract {
            preserves: &[R::V0],
            returns: &[(R::V0, Output::Range(1..=2))],
            ..Default::default()
        },
        Contract {
            returns: &[(R::V0, Output::Entry(R::SP))],
            ..Default::default()
        },
    ] {
        assert!(matches!(
            leaf(&[JR, 0], invalid, 16),
            Err(Error::Contract(ROOT))
        ));
    }
    for words in [
        &[0x0411_03ff, 0, JR, 0][..], // BGEZAL zero,child
        &[0x0320_2809, 0, JR, 0],     // JALR a1,t9
        &[0x03e0_f809, 0, JR, 0],     // JALR ra,ra
        &[0x03e0_0008, 0x03e0_0008],
        &[0x03e0_0008],
        &[0x8fbd_0000, JR, 0], // LW sp,0(sp)
        &[0xaca4_0000, JR, 0], // SW a0,0(a1)
        &[0x4200_0018],        // ERET
    ] {
        assert!(leaf(words, Contract::default(), 16).is_err());
    }
}

#[test]
fn packed_or_copies_both_halves_while_scalar_or_only_copies_one() {
    // POR t0,s0,zero / PADDW s0,zero,zero / JR ra / POR s0,t0,zero.
    // EE Core Instruction Set Manual v6.0, MMI3 POR.
    leaf(&[0x7200_44a9, 0x7000_8008, JR, 0x7100_84a9], BOTH, 16).unwrap();
    for (save, restore) in [(0x0200_4025, 0x7100_84a9), (0x7200_44a9, 0x0100_8025)] {
        rejected(
            leaf(&[save, 0x7000_8008, JR, restore], BOTH, 16).unwrap_err(),
            3,
            Violation::Upper(R::S0),
        );
    }
}

#[test]
fn signed_word_values_and_sign_extending_shifts_have_distinct_premises() {
    let n = 0x8000_0001;
    let to_word = Contract {
        requires: &[(R::A1, n..=n)],
        returns: &[(
            R::A0,
            Output::Range(0xffff_ffff_8000_0001..=0xffff_ffff_8000_0001),
        )],
        ..Default::default()
    };
    leaf(&[JR, 0x0005_2000], to_word, 16).unwrap();
    for op in [0x24a4_0000, 0x00a0_2021] {
        rejected(
            leaf(&[JR, op], to_word, 16).unwrap_err(),
            1,
            Violation::Register(R::A0),
        );
    }
}
