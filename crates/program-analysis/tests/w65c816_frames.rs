//! WDC W65C816S §§2.7, 7.8.3, 7.10 and table 5-5.
//! Expected byte widths come from each explicit source listing.
//! JSR saves two bytes, JSL also saves PBR. RTS leaves PBR alone.
use program_analysis::frames::{Call, Contract, w65c816::verify};
use w65c816::{
    AnalysisPoint as P, CodeLocation as Pc, CpuMode as M, Instruction, RegisterLocation as R,
    ReturnAddressRule::{self as Rule, LongSubroutine as Long, Subroutine as Short},
    Width::{Eight, Sixteen},
    WidthState as W, decode_bytes,
};
fn entry(mode: M) -> P {
    P::new(Pc::new(0x81, 0x1000), mode)
}
fn code(bytes: &[u8], w: W) -> Vec<(Pc, Instruction)> {
    let mut i = 0;
    let mut ops = Vec::new();
    while i < bytes.len() {
        let op = decode_bytes(&bytes[i..], w).unwrap();
        ops.push((Pc::new(0x81, 0x1000 + i as u16), op.instruction));
        i += op.len;
    }
    ops
}
fn leaf(returns: Rule) -> Contract<'static, P, R, Rule> {
    Contract {
        returns,
        alignment: 1,
        calls: &[],
        preserves: &[],
    }
}
const MODES: [M; 5] = [
    M::NATIVE_M8_X8,
    M::NATIVE_M8_X16,
    M::NATIVE_M16_X8,
    M::NATIVE_M16_X16,
    M::Emulation,
];
#[test]
fn return_opcode_and_outgoing_record_are_independent_contracts() {
    for mode in MODES {
        let start = entry(mode);
        for (op, record, target, expected) in [
            (&[0x20, 0, 0x20][..], 2, 0x81, Short),
            (&[0x22, 0, 0x20, 0x84], 3, 0x84, Long),
        ] {
            for (ret, own) in [(0x60, Short), (0x6b, Long)] {
                let ops = code(&[op, &[ret]].concat(), mode.widths());
                for callee in [Short, Long] {
                    let calls = [Call {
                        input: 0,
                        target: P::new(Pc::new(target, 0x2000), mode),
                        returns: callee,
                        preserves: &[],
                    }];
                    for caller in [Short, Long] {
                        let r = verify(
                            &ops,
                            start,
                            &Contract {
                                calls: &calls,
                                ..leaf(caller)
                            },
                        );
                        assert_eq!(
                            r.is_ok(),
                            callee == expected && caller == own,
                            "{mode:?} {callee:?} {caller:?} {r:?}"
                        );
                        if let Ok(proof) = r {
                            assert_eq!(proof.peak, record);
                            assert_eq!(proof.exits, [1]);
                        }
                    }
                }
            }
        }
    }
}
#[test]
fn stack_widths_follow_m_and_x_at_the_executed_instruction() {
    let forms = [(0x48, 0x68), (0xda, 0xfa), (0x5a, 0x7a)];
    for (mode, m, x) in [
        (MODES[0], 1, 1),
        (MODES[1], 1, 2),
        (MODES[2], 2, 1),
        (MODES[3], 2, 2),
        (MODES[4], 1, 1),
    ] {
        for (push, pull) in forms {
            let n = if push == 0x48 { m } else { x };
            let ops = code(&[push, pull, 0x60], mode.widths());
            assert_eq!(verify(&ops, entry(mode), &leaf(Short)).unwrap().peak, n);
        }
        let ops = code(&[0x48, 0xda, 0x5a, 0x7a, 0xfa, 0x68, 0x60], mode.widths());
        assert_eq!(
            verify(&ops, entry(mode), &leaf(Short)).unwrap().peak,
            m + 2 * x
        );
    }
}
#[test]
fn resetting_the_index_width_does_not_restore_high_bytes() {
    let native = M::NATIVE_M16_X16;
    for (r, push, pull) in [(R::X(Sixteen), 0xda, 0xfa), (R::Y(Sixteen), 0x5a, 0x7a)] {
        let regs = [r];
        let c = Contract {
            preserves: &regs,
            ..leaf(Short)
        };
        // SEP #$10 / REP #$10 / RTS. Final widths agree but high bytes are gone.
        let lost = code(&[0xe2, 0x10, 0xc2, 0x10, 0x60], native.widths());
        assert!(verify(&lost, entry(native), &c).is_err());
        verify(&lost, entry(native), &leaf(Short)).unwrap();
        let kept = code(&[push, 0xe2, 0x10, 0xc2, 0x10, pull, 0x60], native.widths());
        verify(&kept, entry(native), &c).unwrap();
        let narrow = code(&[push, 0xe2, 0x10, pull, 0xc2, 0x10, 0x60], native.widths());
        assert!(verify(&narrow, entry(native), &c).is_err());
    }
    let low = [R::X(Eight)];
    verify(
        &code(&[0xc2, 0x10, 0xe2, 0x10, 0x60], W::M8_X8),
        entry(MODES[0]),
        &Contract {
            preserves: &low,
            ..leaf(Short)
        },
    )
    .unwrap();
}
#[test]
fn changed_widths_must_be_explicit_and_settled_on_every_return() {
    let start = entry(MODES[0]);
    for bytes in [
        &[0xc2, 0x20, 0x60][..],
        &[0xd0, 2, 0xc2, 0x10, 0x60],
        &[0x28, 0x60],
        &[0xfb, 0x60],
        &[0x40],
        &[0x68, 0x60],
    ] {
        assert!(verify(&code(bytes, W::M8_X8), start, &leaf(Short)).is_err());
    }
    // REP #$30 / LDA #$1234 / PHA / PLX / SEP #$30 / RTS
    let wide = code(
        &[0xc2, 0x30, 0xa9, 0x34, 0x12, 0x48, 0xfa, 0xe2, 0x30, 0x60],
        W::M16_X16,
    );
    assert_eq!(verify(&wide, start, &leaf(Short)).unwrap().peak, 2);
    // In emulation the same REP cannot change either width.
    assert!(verify(&wide, entry(M::Emulation), &leaf(Short)).is_err());
    assert_eq!(
        verify(
            &code(&[0xc2, 0x30, 0x48, 0xfa, 0x60], W::M8_X8),
            entry(M::Emulation),
            &leaf(Short)
        )
        .unwrap()
        .peak,
        1
    );
}
#[test]
fn only_a_long_return_can_restore_a_changed_program_bank() {
    for (opcode, returns, ok) in [(0x60, Short, false), (0x6b, Long, true)] {
        let mut ops = code(&[0x5c, 0, 0x10, 0x82, opcode], W::M8_X8);
        ops[1].0 = Pc::new(0x82, 0x1000);
        assert_eq!(verify(&ops, entry(MODES[0]), &leaf(returns)).is_ok(), ok);
    }
}

#[test]
fn page_one_must_hold_the_incoming_and_outgoing_records_too() {
    for (rule, ret, limit) in [(Short, 0x60, 253), (Long, 0x6b, 252)] {
        for pushes in [limit, limit + 1] {
            let mut bytes = vec![0x48; pushes];
            bytes.extend(vec![0x68; pushes]);
            bytes.push(ret);
            let ops = code(&bytes, W::M8_X8);
            let r = verify(&ops, entry(M::Emulation), &leaf(rule));
            assert_eq!(r.is_ok(), pushes == limit);
            verify(&ops, entry(M::NATIVE_M8_X8), &leaf(rule)).unwrap();
        }
    }
    let mut bytes = vec![0x48; 251];
    bytes.extend([0x22, 0, 0x20, 0x84]);
    bytes.extend(vec![0x68; 251]);
    bytes.push(0x60);
    let calls = [Call {
        input: 251,
        target: P::new(Pc::new(0x84, 0x2000), M::Emulation),
        preserves: &[],
        returns: Long,
    }];
    let c = Contract {
        calls: &calls,
        ..leaf(Short)
    };
    assert!(verify(&code(&bytes, W::M8_X8), entry(M::Emulation), &c).is_err());
}

#[test]
fn only_a_complete_entry_view_can_be_recovered() {
    use w65c816::AccumulatorView::{Full, Low};
    for (mode, r, bytes) in [
        (
            M::NATIVE_M8_X8,
            R::Accumulator(Low),
            &[0x48, 0xa9, 1, 0x68, 0x60][..],
        ),
        (
            M::NATIVE_M16_X8,
            R::Accumulator(Full),
            &[0x48, 0xa9, 1, 2, 0x68, 0x60],
        ),
    ] {
        let regs = [r];
        let c = Contract {
            preserves: &regs,
            ..leaf(Short)
        };
        verify(&code(bytes, mode.widths()), entry(mode), &c).unwrap();
        assert!(
            verify(
                &code(
                    &[&bytes[1..bytes.len() - 2], &[0x60]].concat(),
                    mode.widths()
                ),
                entry(mode),
                &c
            )
            .is_err()
        );
    }
    // SEP #$20 / PHA / XBA / PLA / REP #$20 / RTS. The hidden byte is lost.
    let c = Contract {
        preserves: &[R::Accumulator(Full)],
        ..leaf(Short)
    };
    assert!(
        verify(
            &code(&[0xe2, 0x20, 0x48, 0xeb, 0x68, 0xc2, 0x20, 0x60], W::M8_X8),
            entry(M::NATIVE_M16_X8),
            &c
        )
        .is_err()
    );
}
