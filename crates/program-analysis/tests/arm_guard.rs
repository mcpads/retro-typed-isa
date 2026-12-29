//! ARM DDI 0100I A3.2, A4 CMP, MSR, STR, STRD, TST and A5.1.
//! Literal instructions keep the expected guard independent of the encoder.
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiArm, Condition::*, Location, ProcessorMode, Register, decode_arm_bytes,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{Policy, Reason, Violation},
};
use typed_isa_core::{AccessKind::Write, AccessOccurrence::Conditional};

#[path = "arm_guard/carry.rs"]
mod carry;

const IRQ: AnalysisPoint = AnalysisPoint::arm(0x0300_0000, ProcessorMode::Irq);
const RAM: u32 = 0x0200_0000;
const CMP_ZERO: u32 = 0xe350_0000;
const CMP_ONE: u32 = 0xe350_0001;
const STR_NE: u32 = 0x1581_0004;

fn reg(n: u8) -> Location {
    Location::Register(IRQ.register_location(Register::new(n).unwrap()))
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

fn blocked(input: usize) -> Result<(), Violation> {
    Err(Violation::Operand {
        input,
        operand: 0,
        kind: Write,
        reason: Reason::Protected {
            region: 0,
            address: RAM + 7,
        },
    })
}

#[test]
fn only_a_proven_false_store_may_overlap_the_last_protected_byte() {
    let p = Policy {
        writable: &[ByteSpan::new(RAM + 4, 4).unwrap()],
        protected: &[ByteSpan::new(RAM + 7, 1).unwrap()],
        ..Policy::default()
    };
    for (r0, decision) in [(Some(0), Some(false)), (Some(1), Some(true)), (None, None)] {
        let mut inputs = vec![(reg(1), RAM)];
        if let Some(n) = r0 {
            inputs.push((reg(0), n));
        }
        let f = facts(&[CMP_ZERO, STR_NE], &inputs);
        assert_eq!(f.verify_memory(&p), blocked(1));
        let g = f.arm_predicates();
        assert_eq!(g.executes(0), Some(true));
        assert_eq!(g.executes(1), decision);
        assert_eq!(g.condition_before(1, NotEqual), decision);
        assert_eq!(g.executes(2), None);
        assert_eq!(g.condition_before(2, Always), None);
        assert_eq!(
            g.verify_memory(&p),
            if r0 == Some(0) { Ok(()) } else { blocked(1) }
        );
        let op = f.memory_operands(1).unwrap()[0];
        assert_eq!(op.source.occurrence, Conditional);
        assert_eq!(op.bytes, Ok(ByteSpan::new(RAM + 4, 4).unwrap()));
    }
}

#[test]
fn guard_does_not_authorize_any_other_unresolved_operand() {
    // STRNE can be skipped. The subsequent unconditional STR still fails.
    let f = facts(&[CMP_ZERO, STR_NE, 0xe581_0004], &[(reg(0), 0)]);
    assert_eq!(
        f.arm_predicates().verify_memory(&Policy::default()),
        Err(Violation::Operand {
            input: 2,
            operand: 0,
            kind: Write,
            reason: Reason::Address(Error::Unresolved)
        })
    );
}

#[test]
fn skipped_producer_retains_the_old_flags() {
    // CMPNE r0,#0 converges on Z=1 from either input Z. CMPEQ leaves
    // every Z=0 input alone. Always executing it would grant a bad write.
    for (cmp, expected) in [(0x1350_0000, Some(false)), (0x0350_0000, None)] {
        let f = facts(&[cmp, STR_NE], &[(reg(0), 0)]);
        let g = f.arm_predicates();
        assert_eq!(g.executes(0), None);
        assert_eq!(g.executes(1), expected);
        assert_eq!(
            g.verify_memory(&Policy::default()).is_ok(),
            expected == Some(false)
        );
    }
}

#[test]
fn distinguish_current_status_saved_status_and_intervening_writes() {
    for (word, expected) in [
        (0xe3a0_3001, Some(false)), // MOV r3,#1
        (0xe3b0_3001, Some(true)),  // MOVS r3,#1
        (0xe352_0000, None),        // CMP r2,#0, unknown r2
        (0xe128_f002, None),        // MSR CPSR_f,r2
        (0xe168_f002, Some(false)), // MSR SPSR_f,r2
        (0x1128_f002, Some(false)), // MSRNE CPSR_f,r2
        (0x1350_0001, Some(false)), // CMPNE r0,#1
    ] {
        let f = facts(&[CMP_ZERO, word, STR_NE], &[(reg(0), 0)]);
        let g = f.arm_predicates();
        assert_eq!(g.executes(2), expected, "{word:08x}");
        assert_eq!(
            g.verify_memory(&Policy::default()).is_ok(),
            expected == Some(false)
        );
    }
}

#[test]
fn compare_uses_the_current_physical_bank_and_the_producer_input() {
    let user = AnalysisPoint::arm(IRQ.location, ProcessorMode::User);
    let other = Location::Register(user.register_location(Register::SP));
    let cmp_sp = 0xe35d_0000;
    let f = facts(&[cmp_sp, STR_NE], &[(other, 0)]);
    assert_eq!(f.arm_predicates().executes(1), None);
    let f = facts(&[cmp_sp, STR_NE], &[(other, 0), (reg(13), 1)]);
    assert_eq!(f.arm_predicates().executes(1), Some(true));
    // MOV r0,#1 / SUBS r0,r0,#1 / STRNE r0,[r1,#4]
    let f = facts(&[0xe3a0_0001, 0xe250_0001, STR_NE], &[(reg(0), 99)]);
    assert_eq!(f.arm_predicates().executes(2), Some(false));
}

#[test]
fn logical_operations_preserve_overflow_and_observe_the_shifter_carry() {
    // CMP r0,#1 overflows for INT_MIN. TST with an unrotated immediate
    // preserves C. Rotating 1 right through 24 bits supplies C=0.
    for (word, carry) in [(0xe310_0001, true), (0xe310_0c01, false)] {
        let f = facts(&[CMP_ONE, word, STR_NE], &[(reg(0), 0x8000_0000)]);
        let g = f.arm_predicates();
        assert_eq!(g.condition_before(2, CarrySet), Some(carry));
        assert_eq!(g.condition_before(2, Overflow), Some(true));
        assert_eq!(g.executes(2), Some(false));
    }
}

#[test]
fn a_join_keeps_every_incoming_observation_including_correlated_n_and_v() {
    // BEQ right / CMP r0,#0 / B merge / right: CMP r0,#k / merge: STRcc
    let diamond = |a, right, store| {
        facts(
            &[0x0a00_0001, CMP_ZERO, 0xea00_0000, right, store],
            &[(reg(0), a)],
        )
    };
    for (right, expected) in [(CMP_ZERO, Some(false)), (CMP_ONE, None)] {
        let f = diamond(0, right, STR_NE);
        let g = f.arm_predicates();
        assert_eq!(g.executes(4), expected);
        assert_eq!(
            g.verify_memory(&Policy::default()).is_ok(),
            expected == Some(false)
        );
    }
    // INT_MIN < 0 and INT_MIN < 1. N and V each disagree across the join.
    let f = diamond(0x8000_0000, CMP_ONE, 0xa581_0004); // STRGE
    let g = f.arm_predicates();
    assert_eq!(g.condition_before(4, Negative), None);
    assert_eq!(g.condition_before(4, Overflow), None);
    assert_eq!(g.executes(4), Some(false));
}

#[test]
fn entry_and_backedges_both_contribute() {
    let branch_back = 0xeaff_fffc;
    for (words, index) in [
        (&[STR_NE, CMP_ZERO, branch_back][..], 0),
        (&[CMP_ZERO, STR_NE, CMP_ONE, branch_back][..], 1),
    ] {
        let f = facts(words, &[(reg(0), 0)]);
        let g = f.arm_predicates();
        assert_eq!(g.executes(index), None);
        assert!(g.verify_memory(&Policy::default()).is_err());
    }
}

#[test]
fn opaque_call_resume_requires_an_independent_entry() {
    let f = facts(&[CMP_ZERO, 0xeb00_0000, STR_NE], &[(reg(0), 0)]);
    assert_eq!(f.graph().opaque_exits().collect::<Vec<_>>(), [1]);
    assert_eq!(f.arm_predicates().executes(2), None);
    let at = AnalysisPoint::arm(IRQ.location + 8, ProcessorMode::Irq);
    let resumed = RegisterAnalysis::<Arm7TdmiArm>::analyze_with_inputs(
        &[(
            at.location,
            decode_arm_bytes(&STR_NE.to_le_bytes()).unwrap(),
        )],
        at,
        &[reg(0)],
        &[(reg(0), 0)],
    )
    .unwrap();
    let g = resumed.arm_predicates();
    assert_eq!(g.executes(0), None);
    assert!(g.verify_memory(&Policy::default()).is_err());
}

#[cfg(feature = "arm946e-s")]
#[test]
fn arm946_pair_is_predicated_and_unconditional_extension_is_not_nv() {
    use arm946e_s::{Arm946EsArm, decode_arm_bytes};
    // CMP r0,#0 / STRDNE r0,[r4,#8]! / BLX #0
    let code =
        [CMP_ZERO, 0x11e4_00f8, 0xfa00_0000].map(|w| decode_arm_bytes(&w.to_le_bytes()).unwrap());
    let f = RegisterAnalysis::<Arm946EsArm>::analyze_with_inputs(
        &[
            (IRQ.location, code[0]),
            (IRQ.location + 4, code[1]),
            (IRQ.location + 8, code[2]),
        ],
        IRQ,
        &[reg(0)],
        &[(reg(0), 0)],
    )
    .unwrap();
    let g = f.arm_predicates();
    assert_eq!(g.executes(1), Some(false));
    assert_eq!(g.executes(2), Some(true));
    g.verify_memory(&Policy::default()).unwrap();
}

#[test]
fn shifted_compare_needs_the_architectural_operand() {
    // CMP r0,r2,LSL #1 / CMP r0,r2,LSL r3 / CMP r0,r2,RRX.
    // The count is the low byte. Both possible RRX results differ from 2.
    for (word, expected) in [
        (0xe150_0082, Some(false)),
        (0xe150_0312, Some(true)),
        (0xe150_0062, Some(true)),
    ] {
        let f = facts(
            &[word, STR_NE],
            &[(reg(0), 2), (reg(2), 1), (reg(3), 0x120)],
        );
        assert_eq!(f.arm_predicates().executes(1), expected);
    }
}

#[test]
fn guard_preserves_address_alternatives_and_both_sides_of_swap() {
    let p = Policy {
        writable: &[ByteSpan::new(RAM, 16).unwrap()],
        protected: &[ByteSpan::new(RAM + 15, 1).unwrap()],
        ..Policy::default()
    };
    for value in [0, 1] {
        let r0 = reg(0);
        let r1 = reg(1);
        // AND r2,r2,#3 / CMP r0,#0 / STRNE r0,[r1,r2,LSL #2]
        let code: Vec<_> = [0xe202_2003, CMP_ZERO, 0x1781_0102]
            .into_iter()
            .enumerate()
            .map(|(i, word)| {
                (
                    IRQ.location + 4 * i as u32,
                    decode_arm_bytes(&word.to_le_bytes()).unwrap(),
                )
            })
            .collect();
        let f = RegisterAnalysis::<Arm7TdmiArm>::analyze_with_inputs(
            &code,
            IRQ,
            &[r0, r1, reg(2)],
            &[(r0, value), (r1, RAM)],
        )
        .unwrap();
        assert_eq!(f.memory_cases(2).unwrap().alternatives().len(), 4);
        let deny = Err(Violation::Operand {
            input: 2,
            operand: 0,
            kind: Write,
            reason: Reason::Protected {
                region: 0,
                address: RAM + 15,
            },
        });
        assert_eq!(f.verify_memory(&p), deny);
        assert_eq!(
            f.arm_predicates().verify_memory(&p),
            if value == 0 { Ok(()) } else { deny }
        );

        // SWPNE r0,r2,[r1]. A readable word alone cannot authorize the write.
        let f = facts(&[CMP_ZERO, 0x1101_0092], &[(r0, value), (r1, RAM)]);
        let policy = Policy {
            readable: p.writable,
            ..Policy::default()
        };
        let g = f.arm_predicates();
        if value == 0 {
            g.verify_memory(&policy).unwrap();
        } else {
            assert!(matches!(
                g.verify_memory(&policy),
                Err(Violation::Operand {
                    input: 1,
                    operand: 1,
                    kind: Write,
                    reason: Reason::Outside { .. }
                })
            ));
        }
    }
}
