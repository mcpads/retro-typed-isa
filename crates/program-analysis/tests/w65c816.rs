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

// WDC §§2.4, 2.7 and Table 5-7. C is B:A in either M state. XBA
// exchanges the two bytes, even when no byte view was requested.
#[test]
fn wide_loads_and_exchanges_keep_the_accumulator_views_consistent() {
    use w65c816::W65C816M16X16;
    let m = CpuMode::NATIVE_M16_X16;
    let c = Register(Accumulator(Full));
    let a = Register(Accumulator(Low));
    let b = Register(Accumulator(High));
    let x = Register(X(Sixteen));
    let xl = Register(X(Eight));
    let xh = Register(XHigh);
    let ops = code(&[0xa9, 0x80, 0x3f, 0xeb, 0xaa, 0x60], m);
    for registers in [
        vec![c.clone(), x.clone()],
        vec![
            a.clone(),
            b.clone(),
            c.clone(),
            x.clone(),
            xl.clone(),
            xh.clone(),
        ],
    ] {
        let f = RegisterAnalysis::<W65C816M16X16>::analyze(
            &ops,
            AnalysisPoint::new(ops[0].0, m),
            &registers,
        )
        .unwrap();
        assert_eq!(f.after(1, &c).unwrap().constant, Some(0x803f));
        assert_eq!(f.after(2, &x).unwrap().constant, Some(0x803f));
        if registers.contains(&a) {
            assert_eq!(f.after(0, &a).unwrap().constant, Some(0x80));
            assert_eq!(f.after(0, &b).unwrap().constant, Some(0x3f));
            for r in [&a, &xl] {
                assert_eq!(f.after(2, r).unwrap().constant, Some(0x3f));
            }
            for r in [&b, &xh] {
                assert_eq!(f.after(2, r).unwrap().constant, Some(0x80));
            }
        }
    }
}

#[test]
fn a_new_low_byte_needs_a_known_b_and_a_narrow_index_has_no_hidden_byte() {
    let m = CpuMode::NATIVE_M8_X8;
    let c = Register(Accumulator(Full));
    let a = Register(Accumulator(Low));
    let b = Register(Accumulator(High));
    let x = Register(X(Sixteen));
    let ops = code(
        &[0xa9, 0xff, 0xeb, 0xa9, 0x34, 0xaa, 0xe8, 0xa5, 0x20, 0x60],
        m,
    );
    let f = RegisterAnalysis::<W65C816M8X8>::analyze(
        &ops,
        AnalysisPoint::new(ops[0].0, m),
        &[
            c.clone(),
            a.clone(),
            b.clone(),
            x.clone(),
            Register(X(Eight)),
        ],
    )
    .unwrap();
    assert_eq!(f.after(0, &c).unwrap().constant, None);
    assert_eq!(f.after(1, &c).unwrap().constant, None);
    assert_eq!(f.after(2, &c).unwrap().constant, Some(0xff34));
    assert_eq!(f.after(3, &x).unwrap().constant, Some(0x34));
    assert_eq!(f.after(4, &x).unwrap().constant, Some(0x35));
    assert_eq!(f.after(5, &c).unwrap().constant, None);
    assert_eq!(f.after(5, &a).unwrap().constant, None);
    assert_eq!(f.after(5, &b).unwrap().constant, Some(0xff));
}

#[test]
fn sep_forces_both_high_index_bytes_to_zero_without_touching_the_low_bytes() {
    use w65c816::W65C816M16X16;
    let mode = CpuMode::NATIVE_M16_X16;
    let ops = code(&[0xa2, 0x12, 0xff, 0xa0, 0x34, 0x80, 0xe2, 0x10], mode);
    let f = RegisterAnalysis::<W65C816M16X16>::analyze(
        &ops,
        AnalysisPoint::new(ops[0].0, mode),
        &[
            Register(X(Sixteen)),
            Register(Y(Sixteen)),
            Register(XHigh),
            Register(YHigh),
        ],
    )
    .unwrap();
    for (r, expected) in [
        (X(Sixteen), 0x12),
        (Y(Sixteen), 0x34),
        (XHigh, 0),
        (YHigh, 0),
    ] {
        assert_eq!(f.after(2, &Register(r)).unwrap().constant, Some(expected));
    }
}

#[test]
fn scratch_outputs_cannot_change_the_next_operand_width() {
    use program_analysis::guarded::ScratchError;
    use w65c816::{Location::Status, StatusLocation::AccumulatorWidth};
    let mode = CpuMode::NATIVE_M16_X8;
    // The next LDA occupies three bytes. SEP #$20 would change its length.
    let ops = code(&[0xa9, 0x34, 0x12], mode);
    let a =
        RegisterAnalysis::<W65C816M16X8>::analyze(&ops, AnalysisPoint::new(ops[0].0, mode), &[])
            .unwrap();
    a.verify_scratch_before(0, std::slice::from_ref(&ops[0].1), &[], |_, _| false)
        .unwrap();
    let sep = decode_bytes(&[0xe2, 0x20], mode.widths())
        .unwrap()
        .instruction;
    assert_eq!(
        a.verify_scratch_before(0, &[sep], &[Status(AccumulatorWidth)], |_, _| false),
        Err(ScratchError::Unsupported(0, Status(AccumulatorWidth)))
    );
}
