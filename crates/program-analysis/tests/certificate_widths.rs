//! A proposed state may carry more rows than a generated witness. Check
//! the stored register width on every row before evaluating addresses.
#![cfg(any(feature = "w65c816", feature = "z80-core"))]
use program_analysis::{
    RegisterAnalysis,
    memory::{
        CertificateError::InvalidState,
        Policy,
        block::{GuardedRepeatState, RepeatState},
    },
};

#[cfg(feature = "w65c816")]
#[test]
fn extra_rows_cannot_shift_a_bank_or_wrap_a_host_addition() {
    use program_analysis::ByteSpan;
    use w65c816::{
        AccumulatorView::Full, AnalysisPoint, CodeLocation, CpuMode, Location::Register,
        RegisterLocation::*, W65C816M8X8, Width::Eight, decode_bytes,
    };
    let mode = CpuMode::NATIVE_M8_X8;
    let at = |n| CodeLocation::new(0x80, n);
    let op = |n, b: &[u8]| (at(n), decode_bytes(b, mode.widths()).unwrap().instruction);
    // MVN followed by STA $0001,X. One transferred byte puts X=1 and DBR=$34.
    let code = [op(0, &[0x54, 0x34, 0x12]), op(3, &[0x9d, 1, 0])];
    let regs = [Accumulator(Full), X(Eight), Y(Eight), DataBank].map(Register);
    let inputs = regs.clone().map(|r| (r, 0));
    let start = || {
        RegisterAnalysis::<W65C816M8X8>::analyze_with_inputs(
            &code,
            AnalysisPoint::new(at(0), mode),
            &regs,
            &inputs,
        )
        .unwrap()
    };
    let guarded = start().with_guarded_repeats().unwrap();
    let whole = start().with_repeats().unwrap();
    let fixed = [65535, 1, 1, 0x34];
    let initial = regs.clone().into_iter().zip(fixed).collect::<Vec<_>>();
    let scalar = RegisterAnalysis::<W65C816M8X8>::analyze_with_inputs(
        &code[1..],
        AnalysisPoint::new(at(3), mode),
        &regs,
        &initial,
    )
    .unwrap();
    let policy = Policy {
        readable: &[ByteSpan::new(0x120000, 1).unwrap()],
        writable: &[ByteSpan::new(0x340000, 3).unwrap()],
        protected: &[],
    };
    guarded
        .certificate()
        .check(guarded.ordinary(), &policy)
        .unwrap();
    whole
        .certificate()
        .check(whole.ordinary(), &policy)
        .unwrap();
    scalar
        .guarded()
        .certificate()
        .check(&scalar, &policy)
        .unwrap();
    for (reg, bad) in [(1, u32::MAX), (1, 256), (3, 0x134), (0, 65536), (2, 256)] {
        let mut values = fixed.map(Some).to_vec();
        values[reg] = Some(bad);
        let mut proof = guarded.certificate();
        let state = proof.states[1].len();
        proof.states[1].push(GuardedRepeatState {
            flags: 0,
            values: values.clone(),
        });
        assert_eq!(
            proof.check(guarded.ordinary(), &policy),
            Err(InvalidState { input: 1, state })
        );
        let mut proof = whole.certificate();
        let state = proof.states[1].len();
        proof.states[1].push(RepeatState { values });
        assert_eq!(
            proof.check(whole.ordinary(), &policy),
            Err(InvalidState { input: 1, state })
        );
        let mut proof = scalar.guarded().certificate();
        proof.states[0][0].values[reg] = Some(vec![fixed[reg], bad]);
        assert_eq!(
            proof.check(&scalar, &policy),
            Err(InvalidState { input: 0, state: 0 })
        );
    }
}

#[cfg(feature = "z80-core")]
#[test]
fn a_wide_z80_byte_cannot_be_a_second_candidate() {
    use z80::{
        ByteRegister::B,
        Instruction::Nop,
        Location::{ByteRegister as R, StackPointer},
        Z80,
    };
    let regs = [R(B), StackPointer];
    let start = || {
        RegisterAnalysis::<Z80>::analyze_with_inputs(
            &[(0, Nop)],
            0,
            &regs,
            &[(R(B), 255), (StackPointer, 65535)],
        )
        .unwrap()
    };
    let g = start().with_guarded_repeats().unwrap();
    let whole = start().with_repeats().unwrap();
    let policy = Policy::default();
    for (i, valid) in [255, 65535].into_iter().enumerate() {
        let mut values = vec![Some(255), Some(65535)];
        values[i] = Some(valid + 1);
        let mut proof = g.certificate();
        proof.states[0].insert(
            0,
            GuardedRepeatState {
                flags: 0,
                values: values.clone(),
            },
        );
        let error = Err(InvalidState { input: 0, state: 0 });
        assert_eq!(proof.check(g.ordinary(), &policy), error);
        let mut proof = whole.certificate();
        proof.states[0].insert(0, RepeatState { values });
        assert_eq!(proof.check(whole.ordinary(), &policy), error);
        let mut proof = whole.ordinary().guarded().certificate();
        proof.states[0][0].values[i] = Some(vec![valid, valid + 1]);
        assert_eq!(proof.check(whole.ordinary(), &policy), error);
    }
}
