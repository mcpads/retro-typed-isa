//! M68000PRM §§2.2, 4. MOVEM.L stores from A7 down to D0 with
//! predecrement. Test against individual MOVE.L restores in ascending
//! order, then reverse the roles. Incoming RTS record is outside the frame.
use m68000::{
    AddressRegister as A, AnalysisPoint as P, CodeLocation as Pc, DataRegister as D,
    Instruction as I, PrivilegeMode as M, Register as R,
};
use program_analysis::frames::{
    Call, Contract, Error, Violation,
    m68000::{certify, verify},
};
use typed_isa_core::PathError;

#[path = "m68000_frames/memory.rs"]
mod memory;

fn entry(mode: M) -> P {
    P::new(Pc::new(0x1000), mode)
}
fn body(words: &[u16]) -> Vec<(Pc, I)> {
    let bytes: Vec<_> = words.iter().copied().flat_map(u16::to_be_bytes).collect();
    m68000::verify_placed_program(&bytes, Pc::new(0x1000))
        .unwrap()
        .into_iter()
        .map(|v| (v.location, v.instruction))
        .collect()
}
fn leaf(saved: &[R]) -> Contract<'_, P, R> {
    Contract {
        alignment: 2,
        returns: (),
        preserves: saved,
        calls: &[],
    }
}
const RTS: u16 = 0x4e75;
const BSR: [u16; 2] = [0x6100, 0x0ffa];
fn reg(n: usize) -> R {
    if n < 8 {
        R::Data(D::ALL[n])
    } else {
        R::Address(A::ALL[n - 8])
    }
}
fn push(n: usize) -> u16 {
    0x2f00 | n as u16
}
fn pop(n: usize) -> u16 {
    (if n < 8 { 0x201f } else { 0x205f }) | ((n % 8) as u16) << 9
}

// M68000PRM pp. 4-116 to 4-120. The immediate EA is 111 100.
// A constant in even the low byte disproves identity for some input.
#[test]
fn immediate_moves_lose_only_the_destination_identity() {
    let d0 = R::Data(D::D0);
    let a2 = R::Address(A::A2);
    for bank in [M::User, M::Supervisor] {
        let at = entry(bank);
        for (words, changed, kept) in [
            (&[0x103c, 0x00ff, RTS][..], d0, a2),
            (&[0x303c, 123, RTS], d0, a2),
            (&[0x203c, 0x1234, 0x5678, RTS], d0, a2),
            (&[0x347c, 0x8000, RTS], a2, d0),
            (&[0x247c, 0, 0, RTS], a2, d0),
        ] {
            let code = body(words);
            let proof = verify(&code, at, &leaf(&[kept])).unwrap();
            assert_eq!(proof.peak, 0);
            assert_eq!(proof.exits, [1]);
            assert_eq!(certify(&code, at, &leaf(&[kept])).unwrap().local(), &proof);
            assert!(matches!(
                verify(&code, at, &leaf(&[kept, changed])),
                Err(Error::Path(PathError::Rejected(1, Violation::Preserve(1))))
            ));
        }
        // Save the entire D0 before a partial overwrite. Restore it on return.
        let saved = body(&[push(0), 0x303c, 123, pop(0), RTS]);
        assert_eq!(verify(&saved, at, &leaf(&[d0])).unwrap().peak, 4);
        // Overwriting a LINK pointer cannot establish the old stack depth.
        let lost = body(&[0x4e52, 0xfffc, 0x347c, 4, 0x4e5a, RTS]);
        assert!(matches!(
            verify(&lost, at, &leaf(&[])),
            Err(Error::Path(PathError::Rejected(2, Violation::Stack)))
        ));
    }
}

#[test]
fn immediate_push_charges_a7_without_saving_a_register() {
    for (words, peak) in [
        (&[0x1f3c, 1, 0x101f, RTS][..], 2),
        (&[0x3f3c, 1, 0x301f, RTS], 2),
        (&[0x2f3c, 0, 1, 0x201f, RTS], 4),
    ] {
        let code = body(words);
        let at = entry(M::Supervisor);
        assert_eq!(verify(&code, at, &leaf(&[reg(10)])).unwrap().peak, peak);
        assert!(matches!(
            verify(&code, at, &leaf(&[reg(0)])),
            Err(Error::Path(PathError::Rejected(2, Violation::Preserve(0))))
        ));
    }
}

#[test]
fn immediate_sources_do_not_justify_an_sp_reset_or_external_memory() {
    let at = entry(M::Supervisor);
    for words in [&[0x3e7c, 4, RTS][..], &[0x2e7c, 0, 4, RTS]] {
        assert!(matches!(
            verify(&body(words), at, &leaf(&[])),
            Err(Error::Path(PathError::Rejected(0, Violation::Stack)))
        ));
    }
    for words in [
        &[0x13fc, 1, 0x00aa, 0x1235, RTS][..], // MOVE.B #1,abs.l
        &[0x3039, 0x0012, 0x3456, RTS],        // MOVE.W abs.l,D0
        &[0x3012, RTS],                        // MOVE.W (A2),D0
        &[0x1ebc, 1, RTS],                     // MOVE.B #1,(A7)
    ] {
        assert!(matches!(
            verify(&body(words), at, &leaf(&[])),
            Err(Error::Path(PathError::Rejected(0, Violation::Unsupported)))
        ));
    }
}

#[test]
fn register_pairs_in_both_directions_follow_the_manual_bit_order() {
    for mode in [M::User, M::Supervisor] {
        for i in 0..15 {
            for j in i + 1..15 {
                let saved = [reg(i), reg(j)];
                let mask = (1 << i) | (1 << j);
                let reversed = (1 << (15 - i)) | (1 << (15 - j));
                let calls = [Call {
                    input: 1,
                    target: P::new(Pc::new(0x2000), mode),
                    preserves: &[],
                    returns: (),
                }];
                let c = Contract {
                    calls: &calls,
                    ..leaf(&saved)
                };
                for (first, second, ok) in [(i, j, true), (j, i, false)] {
                    let code = body(&[
                        0x48e7,
                        reversed,
                        BSR[0],
                        BSR[1],
                        pop(first),
                        pop(second),
                        RTS,
                    ]);
                    let r = verify(&code, entry(mode), &c);
                    assert_eq!(r.is_ok(), ok, "{i} {j} {mode:?} {r:?}");
                    if let Ok(proof) = r {
                        assert_eq!(proof.peak, 12);
                        assert_eq!(proof.calls, [(1, 8)]);
                    }
                    let calls = [Call {
                        input: 2,
                        ..calls[0]
                    }];
                    let code =
                        body(&[push(second), push(first), BSR[0], BSR[1], 0x4cdf, mask, RTS]);
                    let result = verify(&code, entry(mode), &Contract { calls: &calls, ..c });
                    assert_eq!(result.is_ok(), ok, "{i} {j} {mode:?} {result:?}");
                }
            }
        }
    }
}

#[test]
fn movem_word_does_not_restore_an_arbitrary_full_register() {
    // MOVEM.W d0,-(a7) / MOVEQ #1,d0 / MOVEM.W (a7)+,d0 / RTS.
    let words = [0x48a7, 0x8000, 0x7001, 0x4c9f, 1, RTS];
    let saved = [reg(0)];
    let at = entry(M::User);
    assert!(verify(&body(&words), at, &leaf(&saved)).is_err());
    assert_eq!(verify(&body(&words), at, &leaf(&[])).unwrap().peak, 2);
    // MOVE.B d0,-(a7) / MOVE.B (a7)+,d1. A7 steps by two.
    assert_eq!(
        verify(&body(&[0x1f00, 0x121f, RTS]), at, &leaf(&saved))
            .unwrap()
            .peak,
        2
    );
    assert!(
        verify(
            &body(&[0x1f00, 0x121f, RTS]),
            entry(M::Unknown),
            &leaf(&saved)
        )
        .is_err()
    );
}

#[test]
fn link_requires_a_live_frame_pointer_and_a_matching_stack_bank() {
    // LINK a6,#-16 / JSR $2000.L / UNLK a6 / RTS.
    let code = body(&[0x4e56, 0xfff0, 0x4eb9, 0, 0x2000, 0x4e5e, RTS]);
    let saved = [reg(14)];
    for bank in [M::User, M::Supervisor] {
        let mut calls = [Call {
            input: 1,
            target: P::new(Pc::new(0x2000), bank),
            preserves: &saved,
            returns: (),
        }];
        for caller in [M::User, M::Supervisor] {
            let result = verify(
                &code,
                entry(caller),
                &Contract {
                    calls: &calls,
                    ..leaf(&saved)
                },
            );
            assert_eq!(result.is_ok(), caller == bank, "{result:?}");
            if let Ok(p) = result {
                assert_eq!(p.peak, 24);
            }
        }
        calls[0].preserves = &[];
        assert!(
            verify(
                &code,
                entry(bank),
                &Contract {
                    calls: &calls,
                    ..leaf(&saved)
                }
            )
            .is_err()
        );
    }
    for words in [
        &[0x4e56, 0xfff1, 0x4e5e, RTS][..],
        &[0x4e56, 0xfff0, 0x4e5d, RTS],
        &[0x4e5e, RTS],
        &[0x201f, RTS],
        &[0x4e73],
    ] {
        assert!(verify(&body(words), entry(M::User), &leaf(&saved)).is_err());
    }
}

#[test]
fn a_direct_callee_needs_an_even_address_outside_the_24_bit_bus_image() {
    let at = entry(M::Supervisor);
    for (target, ok) in [
        (0x2000u32, true),
        (0x2001, false),
        (0x0100_1002, false),
        (0x0100_1006, false),
        (0x0100_1008, true),
    ] {
        let ops = body(&[0x4eb9, (target >> 16) as u16, target as u16, RTS]);
        let calls = [Call {
            input: 0,
            target: P::new(Pc::new(target), M::Supervisor),
            preserves: &[],
            returns: (),
        }];
        let result = verify(
            &ops,
            at,
            &Contract {
                calls: &calls,
                ..leaf(&[])
            },
        );
        assert_eq!(result.is_ok(), ok, "{target:#010x} {result:?}");
    }
}

#[test]
fn a7_in_a_movem_list_does_not_override_the_final_postincrement() {
    // MOVEM.L d0/a7,-(a7) / MOVEQ #1,d0 / MOVEM.L (a7)+,d0/a7 / RTS
    let ops = body(&[0x48e7, 0x8001, 0x7001, 0x4cdf, 0x8001, RTS]);
    let proof = verify(&ops, entry(M::User), &leaf(&[reg(0)])).unwrap();
    assert_eq!(proof.peak, 8);
    // Discard the low-address word instead. Its identity must not reappear.
    let wrong = body(&[0x48e7, 0x8001, 0x7001, 0x588f, 0x201f, RTS]);
    assert!(verify(&wrong, entry(M::User), &leaf(&[reg(0)])).is_err());
}

#[test]
fn saving_a_link_frame_pointer_protects_it_across_a_volatile_callee() {
    // LINK a6,#-4 / MOVEM.L a6,-(a7) / JSR $2000.L /
    // MOVEM.L (a7)+,a6 / UNLK a6 / RTS.
    let calls = [Call {
        input: 2,
        target: P::new(Pc::new(0x2000), M::User),
        preserves: &[],
        returns: (),
    }];
    let saved = [reg(14)];
    let c = Contract {
        calls: &calls,
        ..leaf(&saved)
    };
    for (mask, live) in [(0x0002, true), (0x0004, false)] {
        let ops = body(&[
            0x4e56, 0xfffc, 0x48e7, mask, 0x4eb9, 0, 0x2000, 0x4cdf, 0x4000, 0x4e5e, RTS,
        ]);
        let r = verify(&ops, entry(M::User), &c);
        assert_eq!(r.is_ok(), live, "{r:?}");
        if let Ok(p) = r {
            assert_eq!(p.peak, 16);
        }
    }
    // A second LINK saves the previous pointer, even with the same An.
    let nested = body(&[0x4e56, 0, 0x4e56, 0xfffc, 0x4e5e, 0x4e5e, RTS]);
    verify(&nested, entry(M::User), &leaf(&saved)).unwrap();
}
