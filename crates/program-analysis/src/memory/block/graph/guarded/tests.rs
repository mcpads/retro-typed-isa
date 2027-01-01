//! Zilog UM008011-0816 pp. 139–143 and W65C816S §3.5.9, table 5-5.
use super::{ByteSpan, Policy, RegisterAnalysis, Violation};
use crate::memory::Reason;
#[cfg(feature = "z80-core")]
use z80::{
    ByteOperand,
    ByteRegister::*,
    Condition, Flag, Instruction as I,
    Location::{self, ByteRegister as R, StackPointer},
    Register16::Hl,
    Z80,
};

#[cfg(feature = "z80-core")]
#[test]
fn widening_in_an_outer_loop_stays_local_to_its_flags() {
    // Only the carry-clear path increments HL and revisits the header.
    // Its unbounded sequence must not erase the carry-set entry at CPIR.
    let code = [
        (0, I::JpCond(Condition::C, 7)),
        (3, I::IncRR(Hl)),
        (4, I::Jp(0)),
        (7, I::Cpir),
    ];
    let regs = [R(H), R(L), R(B), R(C), Location::Flag(Flag::Carry)];
    let inputs = [(R(H), 0x20), (R(L), 0xfe), (R(B), 0), (R(C), 2)];
    let result = RegisterAnalysis::<Z80>::analyze_with_inputs(&code, 0, &regs, &inputs)
        .unwrap()
        .with_guarded_repeats()
        .unwrap();
    let i = (0..code.len())
        .find(|&j| result.ordinary().graph().input_index(j) == Some(3))
        .unwrap();
    assert_eq!(result.values_before(0, &R(L)), None);
    assert_eq!(result.values_before(i, &R(L)), Some(vec![0xfe]));
    assert_eq!(result.values_after(i, &regs[4]), Some(vec![1]));
    assert_eq!(result.blocks(i).unwrap().len(), 1);
    let policy = Policy {
        readable: &[ByteSpan::new(0x20fe, 2).unwrap()],
        ..Policy::default()
    };
    result.verify_memory(&policy).unwrap();
    result
        .certificate()
        .check(result.ordinary(), &policy)
        .unwrap();
}

#[cfg(feature = "z80-core")]
#[test]
fn full_counter_search_retains_carry_and_checks_the_last_wrapped_read() {
    let code = [
        (0, I::Scf),
        (1, I::Cpdr),
        (3, I::LdRR(ByteOperand::IndirectHl, ByteOperand::A)),
    ];
    let regs = [R(H), R(L), R(B), R(C)];
    let inputs = regs.map(|r| (r, 0));
    let result = RegisterAnalysis::<Z80>::analyze_with_inputs(&code, 0, &regs, &inputs)
        .unwrap()
        .with_guarded_repeats()
        .unwrap();
    // C=1. On the last byte Z, S or neither can be set. Before the
    // last byte, the only possible result has both Z and P/V set.
    assert_eq!(
        result.flags_before(2),
        Some((1 << 2) | (1 << 6) | (1 << 10) | (1 << 7))
    );
    assert_eq!(result.values_after(1, &R(L)), None);
    let span = |start, len| ByteSpan::new(start, len).unwrap();
    let all = [span(0, 65536)];
    let policy = Policy {
        readable: &[span(0, 1), span(2, 65534)],
        writable: &all,
        protected: &[],
    };
    assert!(matches!(
        result.verify_memory(&policy),
        Err(Violation::Operand { input: 1, operand: 65535, reason: Reason::Outside { bytes }, .. })
            if bytes == span(1, 1)
    ));
    // Even a complete read grant cannot recover a widened store address.
    assert!(matches!(
        result.verify_memory(&Policy {
            readable: &all,
            ..policy
        }),
        Err(Violation::Operand {
            input: 2,
            reason: Reason::Address(crate::alignment::Error::Unresolved),
            ..
        })
    ));
}

#[cfg(feature = "z80-core")]
#[test]
fn shared_destination_keeps_all_stops_and_early_matches_skip_the_call() {
    // Both outcomes of the first JP arrive at the second JP. Exhaustion
    // exits the inventory. Only early matches reach LD (HL),A and CALL NZ.
    let code = [
        (0, I::Cpir),
        (2, I::JpCond(Condition::Pe, 5)),
        (5, I::JpCond(Condition::Po, 0x4000)),
        (8, I::LdRR(ByteOperand::IndirectHl, ByteOperand::A)),
        (9, I::CallCond(Condition::Nz, 0x5000)),
        (12, I::LdDEA), // Structural call boundary, even on a skipped call.
    ];
    let regs = [R(H), R(L), R(B), R(C), StackPointer];
    let inputs = regs
        .into_iter()
        .zip([0x20, 0xfe, 1, 0, 0x7000])
        .collect::<Vec<_>>();
    let result = RegisterAnalysis::<Z80>::analyze_with_inputs(&code, 0, &regs, &inputs)
        .unwrap()
        .with_guarded_repeats()
        .unwrap();
    assert_eq!(result.branch_taken(1), None);
    assert_eq!(result.branch_taken(2), None);
    assert_eq!(result.values_before(2, &R(C)), Some((0..=255).collect()));
    assert_eq!(result.values_before(3, &R(C)), Some((1..=255).collect()));
    assert_eq!(result.executes(4), Some(false));
    assert_eq!(result.values_after(4, &StackPointer), Some(vec![0x7000]));
    assert!(result.ordinary().graph().successors(4).unwrap().is_empty());
    let policy = Policy {
        readable: &[ByteSpan::new(0x20fe, 256).unwrap()],
        writable: &[ByteSpan::new(0x20ff, 255).unwrap()],
        protected: &[],
    };
    result.verify_memory(&policy).unwrap();
    // The store after the 255th comparison must still be checked.
    let denied = Policy {
        protected: &[ByteSpan::new(0x21fd, 1).unwrap()],
        ..policy
    };
    assert!(matches!(
        result.verify_memory(&denied),
        Err(Violation::Operand {
            input: 3,
            reason: Reason::Protected {
                address: 0x21fd,
                ..
            },
            ..
        })
    ));
}

#[cfg(feature = "w65c816")]
#[test]
fn only_the_skipped_move_can_lack_a_count_and_the_next_store_uses_the_new_bank() {
    use w65c816::{
        AccumulatorView::Full, AnalysisPoint, CodeLocation, CpuMode, Location::Register,
        RegisterLocation::*, W65C816M16X16, Width::Sixteen, decode_bytes,
    };
    let mode = CpuMode::NATIVE_M16_X16;
    let pc = |i| CodeLocation::new(0x80, i);
    let op = |i, bytes: &[u8]| {
        (
            pc(i),
            decode_bytes(bytes, mode.widths()).unwrap().instruction,
        )
    };
    let code = [
        op(0, &[0x38]),             // SEC
        op(1, &[0xb0, 3]),          // BCS to LDA
        op(3, &[0x44, 0x56, 0x78]), // MVP before C is known
        op(6, &[0xa9, 1, 0]),       // LDA #1
        op(9, &[0x54, 0x34, 0x12]), // MVN from bank 12 to bank 34
        op(12, &[0x90, 3]),         // BCC out of the inventory
        op(14, &[0x99, 0, 0]),      // STA $0000,Y
    ];
    let regs = [Accumulator(Full), X(Sixteen), Y(Sixteen), DataBank].map(Register);
    let inputs = [(regs[1].clone(), 0xffff), (regs[2].clone(), 0xffff)];
    let analyze = |start| {
        RegisterAnalysis::<W65C816M16X16>::analyze_with_inputs(
            &code,
            AnalysisPoint::new(pc(start), mode),
            &regs,
            &inputs,
        )
        .unwrap()
        .with_guarded_repeats()
    };
    assert!(matches!(
        analyze(3),
        Err(Violation::Operand {
            input: 2,
            reason: Reason::Address(crate::alignment::Error::Unresolved),
            ..
        })
    ));
    let result = analyze(0).unwrap();
    let index = |input| {
        (0..code.len())
            .find(|&i| result.ordinary().graph().input_index(i) == Some(input))
            .unwrap()
    };
    assert_eq!(result.flags_before(index(2)), Some(0));
    assert!(result.blocks(index(2)).unwrap().is_empty());
    assert_eq!(result.flags_before(index(4)), result.flags_before(index(5)));
    assert_eq!(result.branch_taken(index(5)), Some(false));
    let span = |addr, len| ByteSpan::new(addr, len).unwrap();
    let policy = Policy {
        readable: &[span(0x12ffff, 1), span(0x120000, 1)],
        writable: &[span(0x34ffff, 1), span(0x340000, 3)],
        protected: &[],
    };
    result.verify_memory(&policy).unwrap();
    result
        .certificate()
        .check(result.ordinary(), &policy)
        .unwrap();
    assert!(matches!(
        result.verify_memory(&Policy {
            protected: &[span(0x340002, 1)],
            ..policy
        }),
        Err(Violation::Operand {
            input: 6,
            reason: Reason::Protected {
                address: 0x340002,
                ..
            },
            ..
        })
    ));
}
