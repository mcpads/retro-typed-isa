use program_analysis::RegisterAnalysis;
use w65c816::{
    AccumulatorView::*, AnalysisPoint, CodeLocation, CpuMode, Location::Register,
    RegisterLocation::*, W65C816M8X8, W65C816M8X16, W65C816M16X8, Width::*, decode_bytes,
};

fn code(bytes: &[u8], mode: CpuMode) -> Vec<(CodeLocation, w65c816::Instruction)> {
    let mut pc = 0;
    let mut ops = vec![];
    while pc < bytes.len() {
        let op = decode_bytes(&bytes[pc..], mode.widths()).unwrap();
        ops.push((CodeLocation::new(0x80, pc as u16), op.instruction));
        pc += op.len;
    }
    ops
}

#[test]
fn the_hidden_byte_is_required_for_a_wide_index_and_direct_page() {
    let mode = CpuMode::NATIVE_M8_X16;
    let a = Register(Accumulator(Low));
    let b = Register(Accumulator(High));
    let x = Register(X(Sixteen));
    let y = Register(Y(Sixteen));
    let d = Register(DirectPage);
    // Only the second case sets B, with LDA #$AB / XBA.
    for (start, expected) in [(&[][..], None), (&[0xa9, 0xab, 0xeb][..], Some(0xab34))] {
        let ops = code(
            &[start, &[0xa9, 0x34, 0xaa, 0xa8, 0x5b, 0x60]].concat(),
            mode,
        );
        let analysis = RegisterAnalysis::<W65C816M8X16>::analyze(
            &ops,
            AnalysisPoint::new(ops[0].0, mode),
            &[a.clone(), b.clone(), x.clone(), y.clone(), d.clone()],
        )
        .unwrap();
        for reg in [&x, &y, &d] {
            assert_eq!(
                analysis.before(ops.len() - 1, reg).unwrap().constant,
                expected
            );
        }
    }
}

#[test]
fn index_transfers_mask_or_zero_extend_according_to_m_and_x() {
    let a = Register(Accumulator(Full));
    let x = Register(X(Eight));
    let mode = CpuMode::NATIVE_M16_X8;
    let ops = code(&[0xa9, 0x8f, 0xa6, 0xaa, 0x8a, 0x60], mode);
    let f = RegisterAnalysis::<W65C816M16X8>::analyze(
        &ops,
        AnalysisPoint::new(ops[0].0, mode),
        &[a.clone(), x.clone()],
    )
    .unwrap();
    assert_eq!(f.after(1, &x).unwrap().constant, Some(0x8f));
    assert_eq!(f.after(2, &a).unwrap().constant, Some(0x8f));

    let a = Register(Accumulator(Low));
    let x = Register(X(Sixteen));
    let mode = CpuMode::NATIVE_M8_X16;
    let ops = code(&[0xa2, 0xcd, 0xab, 0x8a, 0x60], mode);
    let f = RegisterAnalysis::<W65C816M8X16>::analyze(
        &ops,
        AnalysisPoint::new(ops[0].0, mode),
        &[a.clone(), x],
    )
    .unwrap();
    assert_eq!(f.after(1, &a).unwrap().constant, Some(0xcd));
}

#[test]
fn emulation_alone_forces_stack_page_one() {
    for (mode, expected) in [(CpuMode::Emulation, 0x180), (CpuMode::NATIVE_M8_X8, 0x80)] {
        let ops = code(&[0xa2, 0x80, 0x9a, 0x3b, 0x60], mode);
        let s = Register(StackPointer);
        let c = Register(Accumulator(Full));
        let f = RegisterAnalysis::<W65C816M8X8>::analyze(
            &ops,
            AnalysisPoint::new(ops[0].0, mode),
            &[Register(X(Eight)), s.clone(), c.clone()],
        )
        .unwrap();
        assert_eq!(f.after(1, &s).unwrap().constant, Some(expected));
        assert_eq!(f.after(2, &c).unwrap().constant, Some(expected));
    }
}
