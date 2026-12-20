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
        &[0x5080_0002, 0],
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
