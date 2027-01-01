//! Control effects around register aliases and bank changes. The raw
//! instructions and expected results follow CPU900H-44 to -155.
use super::*;

#[test]
fn adc_and_sbc_use_the_incoming_carry_and_different_bytes_of_xwa() {
    let xwa = compact(Known(0), 0, Long);
    let base = analyze(
        BANK0,
        &[
            0xc9, 0xc9, 0, // ADC A,0
            0xc8, 0xcb, 0, // SBC W,0
            0xc9, 0x69, // DEC 1,A
            0xd8, 0x61, // INC 1,WA
            0,    // NOP
        ],
        &[L::Flags],
        &[(xwa, 0x1122_80ff), (L::CarryFlag, 1)],
    );
    let g = base.guarded();
    for (i, word, flags) in [
        (1, 0x1122_8000, 6),
        (2, 0x1122_7f00, 1),
        (3, 0x1122_7fff, 8),
        (4, 0x1122_8000, 8),
    ] {
        assert_eq!(g.values_before(i, &xwa), Some(vec![word]));
        assert_eq!(g.flags_before(i), Some(1 << flags));
        assert_eq!(g.values_before(i, &L::Flags), None);
    }
    assert_eq!(g.values_before(1, &L::CarryFlag), Some(vec![1]));
    assert_eq!(g.values_before(2, &L::CarryFlag), Some(vec![0]));
    g.certificate().check(&base, &Policy::default()).unwrap();
}

#[test]
fn unresolved_djnz_preserves_fallthrough_even_with_one_known_bank() {
    let xbc0 = abs(4, Long);
    let bytes = [0xcb, 0x1c, 1, 0x14, 0]; // DJNZ C,+1 / PUSH A / NOP
    let base = analyze(AT, &bytes, &[], &[(xbc0, 2), (SP, 0x100)]);
    let g = base.guarded();
    assert_eq!(g.branch_taken(0), None);
    assert_eq!(g.values_after(0, &xbc0), None);
    assert!(g.verify_memory(&Policy::default()).is_err());
    let mut cert = g.certificate();
    let ok = Policy {
        writable: &[span(0xff, 1)],
        ..Policy::default()
    };
    cert.check(&base, &ok).unwrap();
    let push = (0..3)
        .find(|&i| base.graph().input_index(i) == Some(1))
        .unwrap();
    cert.states[push].clear();
    assert!(cert.check(&base, &ok).is_err());
}

#[test]
fn jp_can_avoid_a_write_but_coincident_arms_keep_it() {
    for (target, carry, safe) in [(5, 1, true), (5, 0, false), (4, 1, false)] {
        // JP C,$100x / PUSH A / NOP
        let base = analyze(
            AT,
            &[0xf1, target, 0x10, 0xd7, 0x14, 0],
            &[],
            &[(L::CarryFlag, carry), (SP, 0x100)],
        );
        let g = base.guarded();
        assert_eq!(g.branch_taken(0), Some(carry == 1));
        assert_eq!(g.verify_memory(&Policy::default()).is_ok(), safe);
        assert_eq!(
            g.certificate().check(&base, &Policy::default()).is_ok(),
            safe
        );
    }
}

#[test]
fn conditional_stack_uses_only_the_admitted_carry_and_does_not_infer_a_return() {
    let bytes = [0xb4, 0xe7, 0x14]; // CALL C,(XIX) / PUSH A
    let code = code(&bytes);
    let bind = |n| Analysis::analyze_with_inputs(&code, AT, &[L::CarryFlag], &[(L::CarryFlag, n)]);
    assert!(matches!(bind(2), Err(AnalysisError::Input(0))));
    let miss = bind(0).unwrap();
    assert!(miss.graph().successors(0).unwrap().is_empty());
    let g = miss.guarded();
    assert_eq!(g.executes(0), Some(false));
    assert!(g.memory_cases(0).unwrap().is_empty());
    g.verify_memory(&Policy::default()).unwrap();
    let cert = g.certificate();
    cert.check(&miss, &Policy::default()).unwrap();
    let hit = bind(1).unwrap();
    assert_eq!(hit.guarded().executes(0), Some(true));
    assert!(cert.check(&hit, &Policy::default()).is_err());
    let any = analyze(AT, &bytes, &[], &[]);
    assert_eq!(any.guarded().executes(0), None);
    for base in [&hit, &any] {
        // Even a full bus grant needs a resolved incoming XSP.
        assert!(
            base.guarded()
                .verify_memory(&Policy {
                    writable: &[ByteSpan::ALL],
                    ..Policy::default()
                })
                .is_err()
        );
    }
}

#[test]
fn pop_flags_reopens_carry_after_a_known_reset() {
    let base = analyze(
        AT,
        &[0x10, 0x19, 0xb0, 0xf7],
        &[L::CarryFlag],
        &[(SP, 0x100)],
    );
    let g = base.guarded();
    assert_eq!(g.values_before(1, &L::CarryFlag), Some(vec![0]));
    assert_eq!(g.flags_before(2), Some(u16::MAX));
    assert_eq!(g.executes(2), None);
    assert_eq!(g.values_after(2, &SP), Some(vec![0x101, 0x105]));
    for (len, ok) in [(4, false), (5, true)] {
        let p = Policy {
            readable: &[span(0x100, len)],
            ..Policy::default()
        };
        assert_eq!(g.verify_memory(&p).is_ok(), ok);
        assert_eq!(g.certificate().check(&base, &p).is_ok(), ok);
    }
}

// CPU900H-44 and Appendix B. LD[I/R] replaces H/V/N only, BIT
// leaves carry alone, EX F,F' can replace all four branch inputs.
#[test]
fn flag_preservation_and_clobbers_reach_the_next_instruction() {
    let inputs = [
        (L::SignFlag, 1),
        (L::ZeroFlag, 0),
        (L::CarryFlag, 1),
        (L::ParityOverflowFlag, 0),
    ];
    let base = analyze(AT, &[0x83, 0x10, 0xcb, 0x33, 5, 0x16, 0], &[], &inputs);
    let g = base.guarded();
    assert_eq!(g.flags_before(0), Some(1 << 10));
    assert_eq!(g.flags_before(1), Some((1 << 10) | (1 << 11)));
    assert_eq!(g.flags_before(2), Some(0xcccc));
    assert_eq!(g.flags_before(3), Some(u16::MAX));
    for (l, n) in inputs {
        assert_eq!(g.values_before(0, &l), Some(vec![n]));
    }
}

#[test]
fn reset_carry_preserves_overflow_and_zero_to_carry_uses_the_old_zero_flag() {
    // RCF / ZCF / JR OV,+1 / NOP / NOP
    for z in [0, 1] {
        for v in [0, 1] {
            let base = analyze(
                AT,
                &[0x10, 0x13, 0x64, 1, 0, 0],
                &[L::CarryFlag],
                &[(L::ZeroFlag, z), (L::ParityOverflowFlag, v)],
            );
            let g = base.guarded();
            assert_eq!(g.values_before(1, &L::CarryFlag), Some(vec![0]));
            assert_eq!(g.values_before(2, &L::CarryFlag), Some(vec![1 - z]));
            assert_eq!(g.branch_taken(2), Some(v == 1));
        }
    }
}
