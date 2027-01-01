//! Renesas SH-1/SH-2/SH-DSP software manual §6.1.36 and SH-4 software
//! manual §9.59. 0101nnnnmmmmdddd reads four bytes at Rm + 4*d.
//! 0001nnnnmmmmdddd stores four bytes at Rn + 4*d.
//! <https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=225>
//! <https://www.renesas.com/en/document/mas/sh-4-software-manual#page=364>
use program_analysis::{ReadyError, RegisterValue, calls::*};
use sh2::{Location as L, Location::Register as Reg, Register as G};
use typed_isa_core::PathError;

fn check(
    words: &[u16],
    args: u32,
    returns: &[(L, RegisterValue<L>)],
) -> Result<Proof, Error<sh2::SemanticError, L>> {
    let code: Vec<_> = words
        .iter()
        .enumerate()
        .map(|(i, &w)| (0x1000 + 2 * i as u32, sh2::decode_word(w).unwrap()))
        .collect();
    let body = Function::new(
        0x1000,
        &code,
        Contract {
            stack_arguments: args,
            preserves: &[Reg(G::R14)],
            returns,
            ..Default::default()
        },
    );
    verify_sh2_with_literals(&[body], 4, &[], |_| false)
}

#[test]
fn displaced_arguments_and_private_words_have_distinct_ownership() {
    // Save R14, copy SP into it. The saved word occupies [-4,0)
    // and the only incoming word occupies [0,4) relative to entry SP.
    let body = |op| [0x2fe6, 0x6ef3, op, 0x6ef6, 0x000b, 0x0009];
    let long = [
        0x2fe6, 0x6ef3, 0x61e3, 0x7104, 0x6012, 0x6ef6, 0x000b, 0x0009,
    ];
    check(&long, 4, &[]).unwrap();
    let saved = [(
        Reg(G::R0),
        RegisterValue::EntryOffset {
            base: Reg(G::R14),
            offset: 0,
        },
    )];
    for op in [0x60e2, 0x50e0, 0x50f0] {
        check(&body(op), 0, &saved).unwrap();
    }
    for op in [0x50e1, 0x50f1] {
        let proof = check(&body(op), 4, &[]).unwrap();
        assert_eq!(proof.stack(0x1000).unwrap().bound(), Some(4));
        assert!(check(&body(op), 4, &saved).is_err());
        assert!(check(&body(op), 0, &[]).is_err());
    }
    for op in [0x50e2, 0x50f2, 0x1e02, 0x1f02, 0x5fe0, 0x5ff0] {
        assert!(
            matches!(
                check(&body(op), 4, &[]),
                Err(Error::Path {
                    source: PathError::Rejected(2, ReadyError::Policy(Violation::Stack(4))),
                    ..
                })
            ),
            "{op:04x}"
        );
    }
}

#[test]
fn later_allocations_do_not_rebase_a_saved_frame_pointer() {
    // R14 = entry SP - 32. SP then moves another word down.
    // R14+36 and SP+40 name the last of two incoming words.
    let body = |op| {
        [
            0x2fe6, 0x7fe4, 0x6ef3, 0x7ffc, op, 0x6fe3, 0x7f1c, 0x6ef6, 0x000b, 0x0009,
        ]
    };
    for (op, required) in [(0x50e8, 4), (0x5ae9, 8), (0x50fa, 8)] {
        let proof = check(&body(op), required, &[]).unwrap();
        assert_eq!(proof.stack(0x1000).unwrap().bound(), Some(36));
        assert!(check(&body(op), required - 4, &[]).is_err());
    }
}

#[test]
fn displaced_saves_restore_only_the_exact_live_word() {
    let result = [(
        Reg(G::R0),
        RegisterValue::EntryOffset {
            base: Reg(G::R4),
            offset: 0,
        },
    )];
    // Store R4 into an allocated word. R0 must receive the input R4.
    let body = |write, read| [0x7ff8, write, read, 0x7f08, 0x000b, 0x0009];
    check(&body(0x1f41, 0x50f1), 0, &result).unwrap();
    for (store, load) in [(0x1f40, 0x50f1), (0x1f41, 0x50f0), (0x1f42, 0x50f2)] {
        assert!(check(&body(store, load), 4, &result).is_err());
    }
    // A stale frame pointer below SP, an unaligned alias and a partial
    // operation must all fail, even when their parent word was allocated.
    for (adjust, load) in [(0x71fc, 0x5010), (0x7101, 0x5010), (0x7100, 0x8510)] {
        let code = [0x7ff8, 0x61f3, adjust, load, 0x7f08, 0x000b, 0x0009];
        assert!(check(&code, 0, &[]).is_err());
    }
}

#[test]
fn external_permissions_cannot_extend_a_frame_or_fill_an_output_gap() {
    // Only [8,12) is lent by the caller. Store R4 there, then attempt
    // another access. No stack access may reach the external policy.
    let run = |op| {
        let code: Vec<_> = [0x1f42, op, 0x000b, 0x0009]
            .into_iter()
            .enumerate()
            .map(|(i, w)| (0x1000 + 2 * i as u32, sh2::decode_word(w).unwrap()))
            .collect();
        let outputs = [(8, Reg(G::R4))];
        let body = Function::new(
            0x1000,
            &code,
            Contract {
                saves: &outputs,
                ..Default::default()
            },
        );
        verify_sh2_with_literals(&[body], 4, &[], |_| panic!("escaped stack access"))
    };
    run(0x50f2).unwrap();
    for op in [0x50f1, 0x1f41, 0x1f43, 0x0f46] {
        assert!(
            matches!(
                run(op),
                Err(Error::Path {
                    source: PathError::Rejected(1, ReadyError::Policy(Violation::Stack(0))),
                    ..
                })
            ),
            "{op:04x}"
        );
    }
}

#[test]
fn primary_sh4_profiles_use_the_same_integer_stack_coordinates() {
    use sh4::{
        FpscrState, FpuPrecision as P, FpuTransferSize as T, GeneralRegisterLocation::Primary,
        Location::General, Register as R,
    };
    for pr in [P::Single, P::Double] {
        for sz in [T::Single, T::Pair] {
            let mode = FpscrState::new(pr, sz);
            let run = |op| {
                let code: Vec<_> = [0x2fe6, 0x6ef3, op, 0x6ef6, 0x000b, 0x0009]
                    .into_iter()
                    .enumerate()
                    .map(|(i, w)| (0x1000 + 2 * i as u32, sh4::decode_word(w, mode).unwrap()))
                    .collect();
                let keep = [General(Primary(R::R14))];
                let body = Function::new(
                    0x1000,
                    &code,
                    Contract {
                        stack_arguments: 4,
                        preserves: &keep,
                        ..Default::default()
                    },
                );
                verify_sh4_with_literals(&[body], mode, 4, &[], |_| false)
            };
            for op in [0x50e0, 0x50f1, 0x50e1, 0x1f01] {
                run(op).unwrap();
            }
            for op in [0x50e2, 0x1e02, 0x5fe1] {
                assert!(run(op).is_err());
            }
        }
    }
}
