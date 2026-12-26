//! WDC Table 5-5. A9 takes two immediate bytes when M=0 and one
//! when M=1. A2 independently takes two when X=0 and one when X=1.
use typed_isa_core::{FlowGraph, PathAction, PathProfile};
use w65c816::{
    AnalysisPoint as P, CodeLocation as Pc, CpuMode as M, Instruction, SemanticError as E,
    W65C816M8X8 as Base, W65C816M8X16, W65C816M16X8, W65C816M16X16, WidthState as W, decode_bytes,
};
fn profile(p: &P) -> Result<PathProfile<Base>, E> {
    Ok(match p.mode().ok_or(E::UnknownMode)?.widths() {
        W::M8_X8 => PathProfile::of::<Base>(),
        W::M8_X16 => PathProfile::of::<W65C816M8X16>(),
        W::M16_X8 => PathProfile::of::<W65C816M16X8>(),
        W::M16_X16 => PathProfile::of::<W65C816M16X16>(),
    })
}
fn ins(offset: u16, b: &[u8], w: W) -> (Pc, Instruction) {
    (
        Pc::new(0x81, offset),
        decode_bytes(b, w).unwrap().instruction,
    )
}
#[test]
fn use_the_same_placed_width_for_semantics_and_encoding() {
    // REP #$20 / LDA #$1234 / REP #$10 / LDX #$5678 / SEP #$20 /
    // LDA #$9a / SEP #$10 / LDX #$bc / RTS.
    let code = [
        ins(0, &[0xc2, 0x20], W::M8_X8),
        ins(2, &[0xa9, 0x34, 0x12], W::M16_X8),
        ins(5, &[0xc2, 0x10], W::M16_X8),
        ins(7, &[0xa2, 0x78, 0x56], W::M16_X16),
        ins(10, &[0xe2, 0x20], W::M16_X16),
        ins(12, &[0xa9, 0x9a], W::M8_X16),
        ins(14, &[0xe2, 0x10], W::M8_X16),
        ins(16, &[0xa2, 0xbc], W::M8_X8),
        ins(18, &[0x60], W::M8_X8),
    ];
    let start = P::new(Pc::new(0x81, 0), M::NATIVE_M8_X8);
    let verify = |ops: &[_]| {
        FlowGraph::<Base>::verify_paths_with_profiles(
            ops,
            start,
            profile,
            |_, _| false,
            (),
            |_, _| None,
            |step, _| {
                Ok::<_, ()>(if step.index == 8 {
                    PathAction::Exit
                } else {
                    PathAction::Continue
                })
            },
        )
    };
    verify(&code).unwrap();
    for (index, wrong) in [
        (1, ins(2, &[0xa9, 0x34], W::M8_X8)),
        (3, ins(7, &[0xa2, 0x78], W::M16_X8)),
        (5, ins(12, &[0xa9, 0x9a, 0xff], W::M16_X16)),
        (7, ins(16, &[0xa2, 0xbc, 0xff], W::M8_X16)),
    ] {
        let mut bad = code.clone();
        bad[index] = wrong;
        assert!(
            matches!(verify(&bad), Err(typed_isa_core::PathError::Encoding(i)) if i == index),
            "{index}"
        );
    }
    // A fixed-width proof must still reject the first mode change.
    assert!(
        FlowGraph::<Base>::verify_paths(
            &code,
            start,
            |_, _| false,
            (),
            |step, _| Ok::<_, ()>(if step.index == 8 {
                PathAction::Exit
            } else {
                PathAction::Continue
            })
        )
        .is_err()
    );
}

#[test]
fn unknown_width_and_disagreeing_arrivals_never_select_a_default() {
    use typed_isa_core::{FlowError, PathError, SequenceError};
    let run = |code: &[_]| {
        FlowGraph::<Base>::verify_paths_with_profiles(
            code,
            P::new(Pc::new(0x81, 0), M::NATIVE_M8_X8),
            profile,
            |_, _| false,
            (),
            |_, _| None,
            |_, _| Ok::<_, ()>(PathAction::Continue),
        )
    };
    for op in [0xfb, 0x28] {
        let ops = [ins(0, &[op], W::M8_X8), ins(1, &[0x60], W::M8_X8)];
        assert!(matches!(
            run(&ops),
            Err(PathError::Flow(FlowError::Semantics(
                SequenceError::Semantics {
                    index: 1,
                    source: E::UnknownMode
                }
            )))
        ));
    }
    let ops = [
        ins(0, &[0xd0, 2], W::M8_X8),
        ins(2, &[0xc2, 0x20], W::M8_X8),
        ins(4, &[0x60], W::M8_X8),
    ];
    assert!(matches!(
        run(&ops),
        Err(PathError::Flow(FlowError::ConflictingEntry(2)))
    ));
}
