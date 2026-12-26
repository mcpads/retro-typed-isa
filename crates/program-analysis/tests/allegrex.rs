//! Scalar test vectors for the ALLEGREX Instruction Manual (PSP Hardware
//! Manual 1.0.0), integer arithmetic, HI/LO transfers and branch delay slots.
//! The snippets use only the common MIPS encodings, checked independently of the profile encoder.
use allegrex::{
    Allegrex, AnalysisPoint, GeneralRegister as R, Instruction,
    Location::{GeneralRegister as G, SpecialRegister as S},
    SpecialRegister::{Hi, Lo},
    VfpuPrefixState, decode_word,
};
use program_analysis::{
    AnalysisError, Definition, RegisterAnalysis, RegisterValue, verify_value_paths_with_inputs,
};
use typed_isa_core::{FlowError, PathAction};

type Facts = RegisterAnalysis<Allegrex>;
const BASE: u32 = 0x1200;
fn entry() -> AnalysisPoint {
    AnalysisPoint::new(BASE, VfpuPrefixState::unknown())
}
fn code(words: &[u32]) -> Vec<(u32, Instruction)> {
    words
        .iter()
        .enumerate()
        .map(|(index, &word)| {
            let addr = BASE + index as u32 * 4;
            (addr, decode_word(word, addr).unwrap())
        })
        .collect()
}

#[test]
fn a_conditional_link_reaches_the_mandatory_slot_on_either_outcome() {
    for op in [0x0510_0002, 0x0511_0002] {
        let seq = code(&[op, 0, 0, 0]);
        let ra = G(R::RA);
        let facts = Facts::analyze(&seq, entry(), &[ra]).unwrap();
        assert_eq!(facts.before(1, &ra).unwrap().constant, Some(BASE + 8));
        assert!(facts.graph().opaque_exits().eq([1]));
    }
}

#[test]
fn sign_affects_only_the_high_product_word_and_unknown_inputs_kill_both() {
    let regs = [G(R::A0), G(R::A1), S(Hi), S(Lo), G(R::V0), G(R::V1)];
    for (mult, high) in [(0x0085_0018, u32::MAX), (0x0085_0019, 2)] {
        // MULT[U] a0,a1 / MFLO v0 / MFHI v1 / LW a0,0(sp) / MULT[U] a0,a1
        let p = code(&[mult, 0x0000_1012, 0x0000_1810, 0x8fa4_0000, mult]);
        let f =
            Facts::analyze_with_inputs(&p, entry(), &regs, &[(G(R::A0), u32::MAX), (G(R::A1), 3)])
                .unwrap();
        assert_eq!(f.after(2, &G(R::V0)).unwrap().constant, Some(0xffff_fffd));
        assert_eq!(f.after(2, &G(R::V1)).unwrap().constant, Some(high));
        for reg in [Hi, Lo] {
            assert_eq!(f.after(4, &S(reg)).unwrap().constant, None);
            assert_eq!(
                f.uses(Definition::Write(0), &S(reg)).unwrap(),
                if reg == Hi { vec![2] } else { vec![1] }
            );
        }
    }
    for bad in [G(R::ZERO), S(Lo), S(Hi)] {
        assert!(matches!(
            Facts::analyze_with_inputs(&code(&[0]), entry(), &[bad], &[(bad, 1)]),
            Err(AnalysisError::Input(0))
        ));
    }
}

#[test]
fn final_argument_is_sampled_after_the_mandatory_slot_and_never_assumed_on_return() {
    // SLL t0,a0,3 / SUBU a1,a1,t0 / JAL 0x4000 / ADDIU a1,a1,-12
    // JR s0 / NOP. The ordinary analysis stops after the first slot.
    let p = code(&[
        0x0004_40c0,
        0x00a8_2823,
        0x0c00_1000,
        0x24a5_fff4,
        0x0200_0008,
        0,
    ]);
    let arg = G(R::A1);
    let regs = [G(R::A0), arg, G(R::T0), G(R::RA)];
    let inputs = [(G(R::A0), 5), (arg, 100)];
    let f = Facts::analyze_with_inputs(&p, entry(), &regs, &inputs).unwrap();
    assert_eq!(f.before(3, &arg).unwrap().constant, Some(60));
    assert_eq!(f.after(3, &arg).unwrap().constant, Some(48));
    assert_eq!(f.before(3, &G(R::RA)).unwrap().constant, Some(BASE + 16));
    assert_eq!(f.graph().slot_owner(3), Some(2));
    assert!(f.before(4, &arg).is_none());
    verify_value_paths_with_inputs::<Allegrex, _, _>(
        &p,
        entry(),
        &regs,
        &inputs,
        (),
        |s, _, before, after| {
            Ok::<_, &str>(match s.index {
                3 => {
                    assert_eq!(after.get(&arg), RegisterValue::Constant(48));
                    PathAction::ResumeCall
                }
                5 => {
                    assert_eq!(before.get(&arg), RegisterValue::Unknown);
                    PathAction::Exit
                }
                _ => PathAction::Continue,
            })
        },
    )
    .unwrap();
}

#[test]
fn wrap_word_math_keep_the_fixed_zero_and_forget_conditional_destinations() {
    // ORI t0,zero,0xffff / ADDU t0,t0,a0 / SLTU t1,t0,a0 / MOVZ t0,v0,a1
    let p = code(&[0x3408_ffff, 0x0104_4021, 0x0104_482b, 0x0045_400a]);
    let t = G(R::T0);
    let f = Facts::analyze_with_inputs(
        &p,
        entry(),
        &[G(R::A0), t, G(R::T1)],
        &[(G(R::A0), 0xffff_0001)],
    )
    .unwrap();
    assert_eq!(f.after(0, &t).unwrap().constant, Some(0xffff));
    assert_eq!(f.after(1, &t).unwrap().constant, Some(0));
    assert_eq!(f.after(2, &G(R::T1)).unwrap().constant, Some(1));
    let last = f.after(3, &t).unwrap();
    assert_eq!(last.constant, None);
    assert_eq!(
        last.definitions,
        [Definition::Write(1), Definition::Write(3)].into()
    );
}

#[test]
fn branch_join_and_unsafe_slots_are_distinct() {
    // LUI t0,0x8000 / BEQ a0,zero,+2 / ORI t0,t0,1 / ADDIU t0,t0,k / NOP
    let t = G(R::T0);
    for k in [0, 1] {
        let p = code(&[0x3c08_8000, 0x1080_0002, 0x3508_0001, 0x2508_0000 | k, 0]);
        let f = Facts::analyze(&p, entry(), &[t]).unwrap();
        let join = (0..5)
            .find(|&i| f.graph().input_index(i) == Some(4))
            .unwrap();
        assert_eq!(
            f.before(join, &t).unwrap().constant,
            (k == 0).then_some(0x8000_0001)
        );
    }
    for words in [
        &[0x1080_0002][..],
        &[0x1080_0002, 0x03e0_0008],
        &[0x5080_0002],
        &[0x5080_0002, 0x03e0_0008],
    ] {
        assert!(matches!(
            Facts::analyze(&code(words), entry(), &[t]),
            Err(AnalysisError::Flow(
                FlowError::MissingSlot(_) | FlowError::UnsafeSlot(_)
            ))
        ));
    }
}

#[test]
fn moves_preserve_relative_bases_and_masks_bound_scaled_indices() {
    // OR t0,a0,zero / ANDI t1,a1,31 / SLL t1,t1,2 / JR ra / ADDIU t0,t0,8
    let words = [
        0x0080_4025,
        0x30a9_001f,
        0x0009_4880,
        0x03e0_0008,
        0x2508_0008,
    ];
    let regs = [G(R::A0), G(R::A1), G(R::T0), G(R::T1)];
    verify_value_paths_with_inputs::<Allegrex, _, _>(
        &code(&words),
        entry(),
        &regs,
        &[],
        (),
        |s, _, _, after| {
            if s.index == 4 {
                assert_eq!(after.get(&regs[2]).offset_from(&regs[0]), Some(8));
                assert_eq!(after.get(&regs[3]).unsigned_range(), Some(0..=124));
                return Ok::<_, &str>(PathAction::Exit);
            }
            Ok(PathAction::Continue)
        },
    )
    .unwrap();
}

#[test]
fn writes_to_each_half_are_independent_and_unmodeled_division_replaces_both() {
    // MTHI a0 / MTLO a1 / MFLO v0 / MFHI v1 / DIVU a0,a1
    let p = code(&[
        0x0080_0011,
        0x00a0_0013,
        0x0000_1012,
        0x0000_1810,
        0x0085_001b,
    ]);
    let regs = [G(R::A0), G(R::A1), S(Hi), S(Lo), G(R::V0), G(R::V1)];
    let f =
        Facts::analyze_with_inputs(&p, entry(), &regs, &[(G(R::A0), 42), (G(R::A1), 7)]).unwrap();
    assert_eq!(f.after(0, &S(Lo)).unwrap().constant, None);
    assert_eq!(f.after(3, &G(R::V0)).unwrap().constant, Some(7));
    assert_eq!(f.after(3, &G(R::V1)).unwrap().constant, Some(42));
    for half in [Hi, Lo] {
        let result = f.after(4, &S(half)).unwrap();
        assert_eq!(result.constant, None);
        assert_eq!(result.definitions, [Definition::Write(4)].into());
    }
}

#[test]
fn logical_shift_and_unsigned_order_survive_an_indirect_call_slot() {
    // SRL t0,a0,4 / XORI t0,t0,0x5a5a / JALR s0,ra / SLTU v0,a1,a0
    let p = code(&[0x0004_4102, 0x3908_5a5a, 0x03e0_8009, 0x00a4_102b]);
    let regs = [G(R::A0), G(R::A1), G(R::T0), G(R::S0), G(R::V0)];
    let f = Facts::analyze_with_inputs(
        &p,
        entry(),
        &regs,
        &[(G(R::A0), 0x8000_0000), (G(R::A1), 0)],
    )
    .unwrap();
    assert_eq!(f.after(1, &G(R::T0)).unwrap().constant, Some(0x0800_5a5a));
    assert_eq!(f.before(3, &G(R::S0)).unwrap().constant, Some(BASE + 16));
    assert_eq!(f.after(3, &G(R::V0)).unwrap().constant, Some(1));
}

#[test]
fn register_mask_aligns_words_and_uses_target_width_on_overflow() {
    // ADDIU t0,a0,63 / ADDIU t1,zero,-64 / AND t0,t0,t1 (or reversed)
    // SRL a1,t0,6 / SLL a2,a1,6. A separate size check must reject wrap.
    for and in [0x0128_4024, 0x0109_4024] {
        let p = code(&[0x2488_003f, 0x2409_ffc0, and, 0x0008_2982, 0x0005_3180]);
        let regs = [G(R::A0), G(R::A1), G(R::A2), G(R::T0), G(R::T1)];
        for (n, bytes) in [
            (1, 64),
            (64, 64),
            (65, 128),
            (0x7fff_ffff, 0x8000_0000),
            (u32::MAX, 0),
        ] {
            let f = Facts::analyze_with_inputs(&p, entry(), &regs, &[(G(R::A0), n)]).unwrap();
            assert_eq!(f.after(3, &G(R::A1)).unwrap().constant, Some(bytes / 64));
            assert_eq!(f.after(4, &G(R::A2)).unwrap().constant, Some(bytes));
        }
        let unknown = Facts::analyze(&p, entry(), &regs).unwrap();
        assert_eq!(unknown.after(4, &G(R::A2)).unwrap().constant, None);
    }
}

// MIPS32 Vol. II, BEQ, BEQL and BNEL. Split before ADDIU on a likely
// branch. Each target must see only the definitions on its own paths.
#[test]
fn a_likely_branch_merges_the_slot_value_with_the_unmodified_path() {
    let t = G(R::T0);
    for (op, slot, skipped, joined) in [
        (0x1080_0002, true, Some(1), Some(1)),  // BEQ a0,zero
        (0x5080_0002, true, Some(0), None),     // BEQL a0,zero
        (0x5000_0002, true, None, Some(1)),     // BEQL zero,zero
        (0x5400_0002, false, Some(0), Some(0)), // BNEL zero,zero
    ] {
        let mut p = code(&[op, 0x2508_0001, 0, 0]);
        // Input order and discovery order need not agree.
        p.reverse();
        let f = Facts::analyze_with_inputs(&p, entry(), &[t], &[(t, 0)]).unwrap();
        let index = |i: usize| (0..4).find(|&n| f.graph().input_index(n) == Some(3 - i));
        assert_eq!(index(1).is_some(), slot);
        assert_eq!(
            index(2).map(|n| f.before(n, &t).unwrap().constant),
            skipped.map(Some)
        );
        let end = f.before(index(3).unwrap(), &t).unwrap();
        assert_eq!(end.constant, joined);
        if joined.is_none() {
            let n = index(1).unwrap();
            assert_eq!(
                end.definitions,
                [Definition::Entry, Definition::Write(n)].into()
            );
            assert_eq!(f.graph().slot_owner(n), Some(0));
        }
    }
}

#[test]
fn a_skipped_slot_cannot_kill_a_live_register_or_satisfy_a_path_obligation() {
    use program_analysis::RegisterProfile;
    use typed_isa_core::{FlowGraph, PathError};
    // BEQL a0,zero,ret / ORI t0,zero,1 / JR ra / NOP.
    // Both executions visit JR. Exactly one reaches it through ORI.
    let p = code(&[0x5080_0001, 0x3408_0001, 0x03e0_0008, 0]);
    let g = FlowGraph::<Allegrex>::propagate_with_slots(&p, entry(), Allegrex::slot).unwrap();
    let live = g.live_in(&G(R::T0), |_| false);
    assert!(live[0]);
    assert!(!live[1]);
    let proof = |track| {
        FlowGraph::<Allegrex>::verify_paths(&p, entry(), Allegrex::slot, false, |s, bit| {
            if track && s.index == 1 {
                *bit = true;
            }
            Ok::<_, ()>(if s.slot_owner == Some(2) {
                PathAction::Exit
            } else {
                PathAction::Continue
            })
        })
    };
    proof(false).unwrap();
    assert!(matches!(proof(true), Err(PathError::Conflict(2))));
}

#[test]
fn the_annulled_arm_of_a_conditional_link_reaches_pc_plus_eight_without_a_call() {
    // MIPS32 BLTZALL writes RA before testing the branch. The taken
    // path is opaque after its slot. No callee summary applies to either arm.
    let p = code(&[0x0492_0004, 0x3408_0001, 0x0200_0008, 0]);
    let t = G(R::T0);
    let ra = G(R::RA);
    let f = Facts::analyze_with_inputs(&p, entry(), &[t, ra], &[(t, 0)]).unwrap();
    assert_eq!(f.graph().slot_owner(1), Some(0));
    assert!(f.graph().opaque_exits().eq([1, 3]));
    assert_eq!(f.graph().predecessors(2).unwrap(), [0]);
    assert_eq!(f.before(2, &t).unwrap().constant, Some(0));
    for n in [1, 2] {
        assert_eq!(f.before(n, &ra).unwrap().constant, Some(BASE + 8));
    }
    // A local JR s0 on the bypass must not summarize a possible call.
    use program_analysis::RegisterProfile;
    use typed_isa_core::{FlowGraph, PathError};
    let proof = FlowGraph::<Allegrex>::verify_paths(&p, entry(), Allegrex::slot, (), |s, _| {
        Ok::<_, ()>(if s.slot_owner.is_some() {
            PathAction::Exit
        } else {
            PathAction::Continue
        })
    });
    assert!(matches!(proof, Err(PathError::Unsupported(1))));
}

// SEB, SEH and an unconditional MOVZ with rt = $zero (MIPS32 Vol. II).
#[test]
fn narrow_signed_fields_can_reach_a_fixed_move_but_not_a_runtime_predicate() {
    let ops = code(&[
        0x7c04_4420, // SEB t0,a0
        0x7c04_4e20, // SEH t1,a0
        0x0100_100a, // MOVZ v0,t0,zero
        0x0125_100a, // MOVZ v0,t1,a1
    ]);
    let f = Facts::analyze_with_inputs(
        &ops,
        entry(),
        &[G(R::A0), G(R::T0), G(R::T1), G(R::V0)],
        &[(G(R::A0), 0x1234_8f80)],
    )
    .unwrap();
    assert_eq!(f.after(0, &G(R::T0)).unwrap().constant, Some(0xffff_ff80));
    assert_eq!(f.after(1, &G(R::T1)).unwrap().constant, Some(0xffff_8f80));
    assert_eq!(f.after(2, &G(R::V0)).unwrap().constant, Some(0xffff_ff80));
    assert_eq!(f.after(3, &G(R::V0)).unwrap().constant, None);
}

// MIPS32 Volume II, EXT and INS. The two rd fields mean width-1 and
// most significant bit respectively. Only a full replacement ignores rt.
#[test]
fn inserts_need_retained_bits_and_extracts_zero_extend() {
    let t = G(R::T0);
    let v = G(R::V0);
    for old in [None, Some(0x1234_5678)] {
        let ops = code(&[
            0x7c88_7a04, // INS t0,a0,8,8
            0x7d02_3a00, // EXT v0,t0,8,8
            0x7c88_f804, // INS t0,a0,0,32
            0x7d08_07c0, // EXT t0,t0,31,1
        ]);
        let mut inputs = vec![(G(R::A0), 0xf000_00cd)];
        if let Some(n) = old {
            inputs.push((t, n));
        }
        let f = Facts::analyze_with_inputs(&ops, entry(), &[G(R::A0), t, v], &inputs).unwrap();
        assert_eq!(f.after(0, &t).unwrap().constant, old.map(|_| 0x1234_cd78));
        assert_eq!(f.after(1, &v).unwrap().constant, old.map(|_| 0xcd));
        assert_eq!(f.after(2, &t).unwrap().constant, Some(0xf000_00cd));
        assert_eq!(f.after(3, &t).unwrap().constant, Some(1));
    }
}

#[test]
fn rotate_counts_use_the_low_five_bits_and_preserve_the_old_count() {
    // ROTRV a1,a0,a1 / ROTR t0,a1,31
    let ops = code(&[0x00a4_2846, 0x0025_47c2]);
    let f = Facts::analyze_with_inputs(
        &ops,
        entry(),
        &[G(R::A0), G(R::A1), G(R::T0)],
        &[(G(R::A0), 0x8000_0001), (G(R::A1), 0xffff_ffe1)],
    )
    .unwrap();
    assert_eq!(f.after(0, &G(R::A1)).unwrap().constant, Some(0xc000_0000));
    assert_eq!(f.after(1, &G(R::T0)).unwrap().constant, Some(0x8000_0001));
}
