//! ARM DDI 0100I A3.2, A4 and A5. On a failed condition even the base
//! write-back is absent. On success, check the old and new base separately.
//! Use raw instruction words and physical register inputs at IRQ entry.
use arm7tdmi::{AnalysisPoint, Arm7TdmiArm, Location, ProcessorMode, Register, decode_arm_bytes};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{Policy, Reason, Violation},
};
use typed_isa_core::{AccessKind::*, AccessOccurrence::Conditional};

const IRQ: AnalysisPoint = AnalysisPoint::arm(0x0300_0000, ProcessorMode::Irq);
const RAM: u32 = 0x0200_0000;
const CMP_ZERO: u32 = 0xe350_0000;

fn reg(n: u8) -> Location {
    Location::Register(IRQ.register_location(Register::new(n).unwrap()))
}

fn span(first: u32, length: u32) -> ByteSpan {
    ByteSpan::new(first, length).unwrap()
}

fn facts(words: &[u32], inputs: &[(Location, u32)]) -> RegisterAnalysis<Arm7TdmiArm> {
    let code: Vec<_> = words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            (
                IRQ.location + 4 * i as u32,
                decode_arm_bytes(&w.to_le_bytes()).unwrap(),
            )
        })
        .collect();
    let tracked: Vec<_> = inputs.iter().map(|(l, _)| *l).collect();
    RegisterAnalysis::analyze_with_inputs(&code, IRQ, &tracked, inputs).unwrap()
}

#[test]
fn post_indexed_store_uses_old_irq_sp_and_only_advances_it_on_ne() {
    // CMP r0,#0 / STRNE r2,[sp],#4 / LDREQ r3,[sp] / LDRNE r4,[sp]
    let words = [CMP_ZERO, 0x148d_2004, 0x059d_3000, 0x159d_4000];
    let sp = reg(13);
    let user = AnalysisPoint::arm(IRQ.location, ProcessorMode::User);
    let other = Location::Register(user.register_location(Register::SP));
    let a = facts(&words, &[(sp, RAM), (other, 0)]);
    assert_eq!(a.before(2, &sp).unwrap().constant, None);
    let g = a.guarded();
    assert_eq!(g.values_before(2, &other), Some(vec![0]));
    assert_eq!(g.values_before(2, &sp), Some(vec![RAM, RAM + 4]));
    for (i, start, kind) in [(1, RAM, Write), (2, RAM, Read), (3, RAM + 4, Read)] {
        let cases = g.memory_cases(i).unwrap();
        assert!(!cases.is_empty());
        for operands in cases {
            assert_eq!(operands.len(), 1);
            assert_eq!(operands[0].bytes, Ok(span(start, 4)));
            assert_eq!(operands[0].source.kind, kind);
            assert_eq!(operands[0].source.occurrence, Conditional);
        }
    }
    let policy = Policy {
        readable: &[span(RAM, 4)],
        writable: &[span(RAM, 4)],
        ..Policy::default()
    };
    assert_eq!(
        g.verify_memory(&policy),
        Err(Violation::Operand {
            input: 3,
            operand: 0,
            kind: Read,
            reason: Reason::Outside {
                bytes: span(RAM + 4, 4)
            },
        })
    );
    let skip = facts(&words, &[(sp, RAM), (reg(0), 0)]);
    assert_eq!(skip.guarded().verify_memory(&policy), Ok(()));
    let wrong = facts(&words, &[(other, RAM)]);
    assert!(matches!(
        wrong.guarded().verify_memory(&policy),
        Err(Violation::Operand {
            input: 1,
            reason: Reason::Address(Error::Unresolved),
            ..
        })
    ));
}

#[test]
fn conditional_block_save_moves_the_base_by_the_full_list_width() {
    // STMDBNE sp!,{r2,lr} / LDR r3,[sp]
    let a = facts(&[0x192d_4004, 0xe59d_3000], &[(reg(13), RAM)]);
    let g = a.guarded();
    assert_eq!(g.values_before(1, &reg(13)), Some(vec![RAM - 8, RAM]));
    let policy = Policy {
        readable: &[span(RAM - 8, 12)],
        writable: &[span(RAM - 8, 8)],
        protected: &[span(RAM - 1, 1)],
    };
    assert!(matches!(
        g.verify_memory(&policy),
        Err(Violation::Operand {
            input: 0,
            kind: Write,
            reason: Reason::Protected { .. },
            ..
        })
    ));
}

#[test]
fn final_block_word_can_fit_while_the_next_store_starts_at_zero() {
    // DDI 0100I A2.7 and A5.4. STMNEIA r1!,{r2} / STRNE r3,[r1].
    // Only the register update wraps. No individual transfer crosses zero.
    let last = u32::MAX - 3;
    let a = facts(&[0x18a1_0004, 0x1581_3000], &[(reg(1), last)]);
    assert_eq!(
        a.arm7_block(0).unwrap().write_back,
        Some(Err(Error::Overflow))
    );
    let g = a.guarded();
    assert_eq!(g.values_after(0, &reg(1)), Some(vec![0, last]));
    let policy = Policy {
        writable: &[span(last, 4)],
        ..Policy::default()
    };
    assert_eq!(
        g.verify_memory(&policy),
        Err(Violation::Operand {
            input: 1,
            operand: 0,
            kind: Write,
            reason: Reason::Outside { bytes: span(0, 4) },
        })
    );
}

#[test]
fn offset_load_to_the_base_destroys_the_old_pointer_only_on_success() {
    // LDRNE r1,[r1] / LDREQ r3,[r1] / LDRNE r4,[r1].
    // A single unresolved path must still block the final access.
    let a = facts(&[0x1591_1000, 0x0591_3000, 0x1591_4000], &[(reg(1), RAM)]);
    let policy = Policy {
        readable: &[span(RAM, 4)],
        ..Policy::default()
    };
    assert_eq!(
        a.guarded().verify_memory(&policy),
        Err(Violation::Operand {
            input: 2,
            operand: 0,
            kind: Read,
            reason: Reason::Address(Error::Unresolved),
        })
    );
}

#[test]
fn pre_and_post_indexed_rrx_use_the_same_old_carry_as_the_condition() {
    // STRCS r2,[r1,r0,RRX]! / STRCC r2,[r1],r0,RRX / LDR r3,[r1]
    // Incoming C supplies bit 31. The shifted-out bit is zero on both paths.
    let high = 0x8000_0060;
    let a = facts(
        &[0x27a1_2060, 0x3681_2060, 0xe591_3000],
        &[(reg(1), 0x20), (reg(0), 0x80)],
    );
    assert_eq!(
        a.memory_operands(0).unwrap()[0].bytes,
        Err(Error::Unresolved)
    );
    let g = a.guarded();
    assert_eq!(g.values_before(2, &reg(1)), Some(vec![0x60, high]));
    let policy = Policy {
        readable: &[span(0x60, 4), span(high, 4)],
        writable: &[span(0x20, 4), span(high, 4)],
        ..Policy::default()
    };
    assert_eq!(g.verify_memory(&policy), Ok(()));
    g.certificate().check(&a, &policy).unwrap();
    let other = Policy {
        writable: &[span(0x20, 4)],
        ..policy
    };
    assert_eq!(
        g.verify_memory(&other),
        Err(Violation::Operand {
            input: 0,
            operand: 0,
            kind: Write,
            reason: Reason::Outside {
                bytes: span(high, 4)
            },
        })
    );
}

#[test]
fn correlated_addresses_become_ambiguous_when_cpsr_changes() {
    // ADDNE r1,r1,#4 / MSR [C,S]PSR_f,r2 / STREQ r0,[r1].
    // Only a write to the current flags can admit the updated address.
    let policy = Policy {
        writable: &[span(RAM, 4)],
        ..Policy::default()
    };
    for (msr, safe) in [(0xe168_f002, true), (0xe128_f002, false)] {
        let a = facts(&[0x1281_1004, msr, 0x0581_0000], &[(reg(1), RAM)]);
        assert_eq!(a.guarded().verify_memory(&policy).is_ok(), safe);
        assert_eq!(a.guarded().certificate().check(&a, &policy).is_ok(), safe);
    }
}

#[test]
fn a_conditional_link_updates_irq_lr_without_inferring_a_return_edge() {
    // BLNE +0 / STR r0,[r1]. The return address is the instruction
    // after BL, independently of the PC bias of the branch target.
    let lr = reg(14);
    let a = facts(&[0x1b00_0000, 0xe581_0000], &[(lr, 0x1000)]);
    let g = a.guarded();
    assert_eq!(g.values_after(0, &lr), Some(vec![0x1000, IRQ.location + 4]));
    assert_eq!(a.graph().opaque_exits().collect::<Vec<_>>(), [0]);
    assert_eq!(g.memory_cases(1), None);
}

#[test]
fn a_flag_producer_splits_joined_values_before_overwriting_its_source() {
    // ADDNE r1,r1,#4 / MSR CPSR_f,r2 / SUBS r1,r1,#4
    // STREQ r0,[r1] / STRNE r0,[r1,#4].
    // The unknown status destroys the original correlation. SUBS must
    // pair zero with Z set and four with Z clear. Neither store uses 4.
    let a = facts(
        &[
            0x1281_1004,
            0xe128_f002,
            0xe251_1004,
            0x0581_0000,
            0x1581_0004,
        ],
        &[(reg(1), 4)],
    );
    let g = a.guarded();
    assert_eq!(g.values_before(2, &reg(1)), Some(vec![4, 8]));
    assert_eq!(g.values_after(2, &reg(1)), Some(vec![0, 4]));
    for (i, start) in [(3, 0), (4, 8)] {
        let cases = g.memory_cases(i).unwrap();
        assert_eq!(cases.len(), 1);
        assert_eq!(cases[0].len(), 1);
        assert_eq!(cases[0][0].bytes, Ok(span(start, 4)));
    }
}

#[cfg(feature = "arm946e-s")]
#[test]
fn arm946_pair_advances_the_base_on_only_the_executing_path() {
    // STRDNE r0,[r4,#8]! / LDRNE r2,[r4] / LDREQ r3,[r4]
    let code: Vec<_> = [0x11e4_00f8u32, 0x1594_2000, 0x0594_3000]
        .into_iter()
        .enumerate()
        .map(|(i, w)| {
            (
                IRQ.location + 4 * i as u32,
                arm946e_s::decode_arm_bytes(&w.to_le_bytes()).unwrap(),
            )
        })
        .collect();
    let r4 = reg(4);
    let a = RegisterAnalysis::<arm946e_s::Arm946EsArm>::analyze_with_inputs(
        &code,
        IRQ,
        &[r4],
        &[(r4, RAM)],
    )
    .unwrap();
    let g = a.guarded();
    assert_eq!(g.values_before(1, &r4), Some(vec![RAM, RAM + 8]));
    let policy = Policy {
        readable: &[span(RAM, 4), span(RAM + 8, 4)],
        writable: &[span(RAM + 8, 8)],
        ..Policy::default()
    };
    assert_eq!(g.verify_memory(&policy), Ok(()));
    g.certificate().check(&a, &policy).unwrap();
    let deny = Policy {
        protected: &[span(RAM + 15, 1)],
        ..policy
    };
    assert!(matches!(
        g.verify_memory(&deny),
        Err(Violation::Operand {
            input: 0,
            kind: Write,
            reason: Reason::Protected { .. },
            ..
        })
    ));
}
