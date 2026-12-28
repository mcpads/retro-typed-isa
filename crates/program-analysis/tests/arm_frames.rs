//! ARM DDI 0100I A4.1.8, A4.1.10, A4.1.20 and A7.1.49.
//! The source listings select the execution states and register order.
//! ARMv4T loads of PC retain the current state. ARMv5TE selects via bit 0.
use arm7tdmi::{
    AnalysisPoint as P,
    ExecutionState::{self, Arm, Thumb},
    ProcessorMode as Mode, Register as R,
};
use program_analysis::frames::{Call, Contract, arm::*};

fn a(words: &[u32]) -> Vec<(u32, arm7tdmi::ArmInstruction)> {
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            (
                0x1000 + i as u32 * 4,
                arm7tdmi::decode_arm_bytes(&w.to_le_bytes()).unwrap(),
            )
        })
        .collect()
}
fn t(words: &[u16]) -> Vec<(u32, arm7tdmi::ThumbInstruction)> {
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            (
                0x1000 + i as u32 * 2,
                arm7tdmi::decode_thumb_bytes(&w.to_le_bytes()).unwrap(),
            )
        })
        .collect()
}
fn leaf(returns: ExecutionState) -> Contract<'static, P, R, ExecutionState> {
    Contract {
        alignment: 8,
        returns,
        preserves: &[],
        calls: &[],
    }
}
const AT: P = P::arm(0x1000, Mode::Irq);
const TH: P = P::thumb(0x1000, Mode::Irq);
const BX: u32 = 0xe12f_ff1e;
const PUSH: u32 = 0xe92d_4010;
const POP: u32 = 0xe8bd_8010;
const BL: u32 = 0xeb00_03fd;

#[test]
fn bx_requires_the_original_link_and_a_known_physical_bank() {
    for state in [Arm, Thumb] {
        for mode in [
            Mode::User,
            Mode::System,
            Mode::Irq,
            Mode::Fiq,
            Mode::Supervisor,
            Mode::Abort,
            Mode::Undefined,
            Mode::Unknown,
        ] {
            let at = P::arm(0x1000, mode);
            for words in [&[BX][..], &[0xe1a0_400e, 0xe3a0_e000, 0xe12f_ff14]] {
                assert_eq!(
                    verify_arm7(&a(words), at, &leaf(state)).is_ok(),
                    mode != Mode::Unknown
                );
            }
            assert!(verify_arm7(&a(&[0xe3a0_e000, BX]), at, &leaf(state)).is_err());
            assert!(verify_arm7(&a(&[0x13a0_e000, BX]), at, &leaf(state)).is_err());
        }
        // MOV pc,lr does not exchange states.
        assert_eq!(
            verify_arm7(&a(&[0xe1a0_f00e]), AT, &leaf(state)).is_ok(),
            state == Arm
        );
        assert!(verify_thumb7(&t(&[0x4770]), TH, &leaf(state)).is_ok());
    }
    assert!(verify_arm7(&a(&[BX]), AT, &leaf(ExecutionState::Unknown)).is_err());
}

#[test]
fn stmdb_and_ldmia_order_link_and_preserved_registers_independently() {
    let saved = [R::new(4).unwrap()];
    let calls = [Call {
        input: 1,
        target: P::arm(0x2000, Mode::Irq),
        preserves: &[],
        returns: Arm,
    }];
    let c = Contract {
        preserves: &saved,
        calls: &calls,
        ..leaf(Arm)
    };
    for pushed in 0..=12 {
        for popped in 0..=12 {
            let words = [0xe92d_4000 | 1 << pushed, BL, 0xe8bd_8000 | 1 << popped];
            let result = verify_arm7(&a(&words), AT, &c);
            if pushed == 4 && popped == 4 {
                let report = result.unwrap();
                assert_eq!(report.peak, 8);
                assert_eq!(report.calls, [(1, 8)]);
                assert_eq!(report.exits, [2]);
            } else {
                assert!(result.is_err(), "{pushed} {popped}");
            }
        }
    }
    for (target, returns) in [
        (P::thumb(0x2000, Mode::Irq), Arm),
        (P::arm(0x2000, Mode::User), Arm),
        (P::arm(0x2000, Mode::Irq), Thumb),
    ] {
        let bad = [Call {
            target,
            returns,
            ..calls[0]
        }];
        assert!(verify_arm7(&a(&[PUSH, BL, POP]), AT, &Contract { calls: &bad, ..c }).is_err());
    }
    assert!(verify_arm7(&a(&[PUSH, BL, POP]), AT, &leaf(Arm)).is_err());
    assert!(verify_arm7(&a(&[0xe92d_4000, BL, 0xe8bd_8000]), AT, &c).is_err());
    assert!(
        verify_arm7(
            &a(&[PUSH, BL, POP]),
            AT,
            &Contract {
                returns: Thumb,
                ..c
            }
        )
        .is_err()
    );
    // LDMIA sp!,{r4,lr} / BX lr supports exchange on ARM7 too.
    verify_arm7(
        &a(&[PUSH, BL, 0xe8bd_4010, BX]),
        AT,
        &Contract {
            returns: Thumb,
            ..c
        },
    )
    .unwrap();
}

#[test]
fn only_complete_sp_relative_word_saves_restore_the_original_link() {
    // SUB sp,sp,#8 / STR lr,[sp,#4] / BL $2004 / LDR lr,[sp,#off] / ADD sp,sp,#8 / BX lr.
    let calls = [Call {
        input: 2,
        target: P::arm(0x2004, Mode::Irq),
        returns: Arm,
        preserves: &[],
    }];
    let c = Contract {
        calls: &calls,
        ..leaf(Thumb)
    };
    for off in 0..=8 {
        let ops = a(&[
            0xe24d_d008,
            0xe58d_e004,
            BL,
            0xe59d_e000 | off,
            0xe28d_d008,
            BX,
        ]);
        assert_eq!(verify_arm7(&ops, AT, &c).is_ok(), off == 4);
    }
    for bad in [0x158d_e004, 0xe58d_e008, 0xe581_e004, 0xe58d_e001] {
        assert!(
            verify_arm7(
                &a(&[0xe24d_d008, bad, BL, 0xe59d_e004, 0xe28d_d008, BX]),
                AT,
                &c
            )
            .is_err()
        );
    }
    // BNE skips a write over the saved LR. Both paths must be safe.
    assert!(verify_arm7(&a(&[PUSH, 0x1a00_0000, 0xe58d_0004, POP]), AT, &leaf(Arm)).is_err());
    verify_arm7(&a(&[PUSH, 0x1a00_0000, 0xe58d_0000, POP]), AT, &leaf(Arm)).unwrap();
}

#[test]
fn thumb_stack_and_exchange_follow_the_caller_contract() {
    // PUSH {r4,lr} / MOV r4,#0 / POP {r4,pc}.
    let body = t(&[0xb510, 0x2400, 0xbd10]);
    let saved = [R::new(4).unwrap()];
    for returns in [Arm, Thumb] {
        let c = Contract {
            preserves: &saved,
            ..leaf(returns)
        };
        assert_eq!(verify_thumb7(&body, TH, &c).is_ok(), returns == Thumb);
        // POP {r4} / POP {r3} / BX r3.
        verify_thumb7(&t(&[0xb510, 0xbc10, 0xbc08, 0x4718]), TH, &c).unwrap();
    }
    // POP {r0,pc} does not touch r4. It remains intact only when
    // instructions between the save and the pop have not clobbered it.
    let c = Contract {
        preserves: &saved,
        ..leaf(Thumb)
    };
    verify_thumb7(&t(&[0xb510, 0xbd01]), TH, &c).unwrap();
    assert!(verify_thumb7(&t(&[0xb510, 0x2400, 0xbd01]), TH, &c).is_err());
}

#[test]
fn thumb_bl_is_one_paired_call_and_returns_to_thumb() {
    // PUSH {r4,lr} / BL $2000 / POP {r4,pc}.
    let body = [
        (0x1000, t(&[0xb510])[0].1),
        (
            0x1002,
            arm7tdmi::decode_thumb_bytes(&[0, 0xf0, 0xfd, 0xff]).unwrap(),
        ),
        (0x1006, t(&[0xbd10])[0].1),
    ];
    let calls = [Call {
        input: 1,
        target: P::thumb(0x2000, Mode::Irq),
        returns: Thumb,
        preserves: &[],
    }];
    verify_thumb7(
        &body,
        TH,
        &Contract {
            calls: &calls,
            ..leaf(Thumb)
        },
    )
    .unwrap();
    let bad = [Call {
        returns: Arm,
        ..calls[0]
    }];
    assert!(
        verify_thumb7(
            &body,
            TH,
            &Contract {
                calls: &bad,
                ..leaf(Thumb)
            }
        )
        .is_err()
    );
}

#[cfg(feature = "arm946e-s")]
#[test]
fn armv5_blx_changes_state_and_load_of_pc_can_exchange_back() {
    use arm946e_s::{decode_arm_bytes, decode_thumb_bytes};
    let ops = [PUSH, 0xfa00_03fd, POP]
        .into_iter()
        .enumerate()
        .map(|(i, w)| {
            (
                0x1000 + 4 * i as u32,
                decode_arm_bytes(&w.to_le_bytes()).unwrap(),
            )
        })
        .collect::<Vec<_>>();
    let calls = [Call {
        input: 1,
        target: P::thumb(0x2000, Mode::Irq),
        returns: Arm,
        preserves: &[],
    }];
    verify_arm946(
        &ops,
        AT,
        &Contract {
            calls: &calls,
            ..leaf(Thumb)
        },
    )
    .unwrap();
    let bad = [Call {
        target: P::arm(0x2000, Mode::Irq),
        ..calls[0]
    }];
    assert!(
        verify_arm946(
            &ops,
            AT,
            &Contract {
                calls: &bad,
                ..leaf(Thumb)
            }
        )
        .is_err()
    );
    // At $1002 the BLX displacement is relative to the rounded PC $1004.
    let thumb = [
        (0x1000, decode_thumb_bytes(&[0x10, 0xb5]).unwrap()),
        (0x1002, decode_thumb_bytes(&[0, 0xf0, 0xfe, 0xef]).unwrap()),
        (0x1006, decode_thumb_bytes(&[0x10, 0xbd]).unwrap()),
    ];
    let call = [Call {
        input: 1,
        target: P::arm(0x2000, Mode::Irq),
        returns: Thumb,
        preserves: &[],
    }];
    verify_thumb946(
        &thumb,
        TH,
        &Contract {
            calls: &call,
            ..leaf(Arm)
        },
    )
    .unwrap();
    let same = a(&[PUSH, POP]);
    let arm9 = same
        .clone()
        .into_iter()
        .map(|(pc, i)| (pc, arm946e_s::ArmInstruction::Armv4T(i)))
        .collect::<Vec<_>>();
    assert!(verify_arm7(&same, AT, &leaf(Thumb)).is_err());
    verify_arm946(&arm9, AT, &leaf(Thumb)).unwrap();
    let mov = [(
        0x1000,
        decode_arm_bytes(&0xe1a0_f00eu32.to_le_bytes()).unwrap(),
    )];
    assert!(verify_arm946(&mov, AT, &leaf(Thumb)).is_err());
}

#[test]
fn releasing_then_reallocating_bytes_does_not_recover_the_old_save() {
    // A single-register pre-decrement store and post-increment PC load.
    let save = 0xe52d_e004;
    let load = 0xe49d_f004;
    verify_arm7(&a(&[save, 0xe3a0_e000, load]), AT, &leaf(Arm)).unwrap();
    assert!(verify_arm7(&a(&[save, 0xe28d_d004, 0xe24d_d004, load]), AT, &leaf(Arm)).is_err());
    // The same Thumb SP-relative word, with and without a destructive store.
    for (store, ok) in [(0x9100, true), (0x9101, false)] {
        // MOV r0,lr / SUB sp,#8 / STR r0,[sp,#4] / STR r1,[sp,#n] /
        // LDR r0,[sp,#4] / ADD sp,#8 / BX r0.
        let ops = t(&[0x4670, 0xb082, 0x9001, store, 0x9801, 0xb002, 0x4700]);
        assert_eq!(verify_thumb7(&ops, TH, &leaf(Arm)).is_ok(), ok);
    }
}

#[test]
fn declarations_are_exact_and_backedges_cannot_hide_loss_of_the_link() {
    let c = Call {
        input: 1,
        target: P::arm(0x2000, Mode::Irq),
        returns: Arm,
        preserves: &[],
    };
    for calls in [
        &[c, c][..],
        &[Call { input: 2, ..c }],
        &[Call { input: 3, ..c }],
    ] {
        assert!(verify_arm7(&a(&[PUSH, BL, POP]), AT, &Contract { calls, ..leaf(Arm) }).is_err());
    }
    // MOV r4,lr / BNE exit / MOV r4,#0 / B loop / BX r4.
    let mut ops = a(&[
        0xe1a0_400e,
        0x1a00_0001,
        0xe3a0_4000,
        0xeaff_fffc,
        0xe12f_ff14,
    ]);
    assert!(verify_arm7(&ops, AT, &leaf(Arm)).is_err());
    ops[2].1 = a(&[0xe3a0_1000])[0].1;
    verify_arm7(&ops, AT, &leaf(Arm)).unwrap();
}

#[test]
fn block_saves_and_restores_agree_with_individual_words() {
    use program_analysis::frames::{
        Error::Path,
        Violation::{Preserve, Return},
    };
    use typed_isa_core::PathError::Rejected;

    // Use scalar accesses on one side so two reversed lists cannot cancel.
    // STMDB sp!,{r4,r8,lr} / MOV r4,#0 / MOV r8,#0 / LDR r4,[sp] /
    // LDR r8,[sp,#4] / LDR lr,[sp,#8] / ADD sp,sp,#12 / BX lr.
    let regs = [R::new(4).unwrap(), R::new(8).unwrap()];
    let c = Contract {
        preserves: &regs,
        ..leaf(Arm)
    };
    let save = [
        0xe92d_4110,
        0xe3a0_4000,
        0xe3a0_8000,
        0xe59d_4000,
        0xe59d_8004,
        0xe59d_e008,
        0xe28d_d00c,
        BX,
    ];
    verify_arm7(&a(&save), AT, &c).unwrap();
    // SUB sp,sp,#12 / STR r4,[sp] / STR r8,[sp,#4] / STR lr,[sp,#8] /
    // LDMIA sp!,{r4,r8,pc}.
    let mut restore = [
        0xe24d_d00c,
        0xe58d_4000,
        0xe58d_8004,
        0xe58d_e008,
        0xe8bd_8110,
    ];
    verify_arm7(&a(&restore), AT, &c).unwrap();
    restore[1] = 0xe58d_8000; // Save r8 twice, losing r4.
    assert!(matches!(
        verify_arm7(&a(&restore), AT, &c),
        Err(Path(Rejected(4, Preserve(0))))
    ));
    // The original stack depth and register count alone cannot certify LR.
    assert!(matches!(
        verify_arm7(&a(&[0xe92d_0030, POP]), AT, &c),
        Err(Path(Rejected(1, Return)))
    ));

    // PUSH {r4,r7,lr} / STR r2,[sp,#4] / POP {r4,r7,pc}.
    let saved = [R::new(4).unwrap(), R::new(7).unwrap()];
    let thumb = Contract {
        preserves: &saved,
        ..leaf(Thumb)
    };
    assert!(matches!(
        verify_thumb7(&t(&[0xb590, 0x9201, 0xbd90]), TH, &thumb),
        Err(Path(Rejected(2, Preserve(1))))
    ));
}
