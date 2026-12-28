//! NEC V Series MOV(1), POP, EI. V30MZ §5.3, including the final
//! qualification for an already set IE. Intel 80386 PRM §§3.10, 9.2.
//! A recognition delay cannot unconditionally set the enable flag.
use typed_isa_core::{AccessKind::Write, StaticSemantics};
use v30::V30;
use v30mz::V30Mz;

// Both 8C and 8E, all admitted segment selectors, all register r/m
// values and one memory form. The bool identifies a write to SS.
fn segment_transfers(intel: bool) -> Vec<(Vec<u8>, bool)> {
    let mut rows = vec![(vec![0x07], false), (vec![0x17], true), (vec![0x1f], false)];
    for segment in 0..if intel { 6 } else { 4 } {
        for rm in [0, 0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7] {
            let m = segment * 8 + rm;
            rows.push((vec![0x8c, m], false));
            if segment != 1 {
                rows.push((vec![0x8e, m], segment == 2));
            }
        }
    }
    if intel {
        // LSS is atomic, without the MOV/POP SS inhibition.
        for bytes in [[0x0f, 0xa1], [0x0f, 0xa9]] {
            rows.push((bytes.to_vec(), false));
        }
        rows.push((vec![0x0f, 0xb2, 0x00], false));
    }
    rows
}

#[test]
fn v_series_segments() {
    use v30::{AnalysisPoint, CodeLocation, Flag, InterruptState::*, Location};
    let mut wrong = [[0; 3]; 2];
    for (op, ss) in segment_transfers(false) {
        for prefix in [&[][..], &[0x26], &[0x36], &[0x2e, 0x3e], &[0xf0]] {
            // NEC segment overrides require a memory operand. BUSLOCK
            // may stand before a register transfer.
            if !matches!(prefix, [] | [0xf0]) && !matches!(op.as_slice(), [_, 0..=63]) {
                continue;
            }
            let bytes = [prefix, op.as_slice()].concat();
            for state in [
                Enabled,
                Disabled,
                Unknown,
                EnableAfterNextInstruction,
                InhibitedAfterStackSegmentLoad,
            ] {
                let at = AnalysisPoint::new(
                    CodeLocation {
                        seg: 0x29,
                        off: 0x300,
                    },
                    state,
                );
                let (a, v) = V30::decode_with_semantics(&bytes, &at).unwrap();
                let (b, m) = V30Mz::decode_with_semantics(&bytes, &at).unwrap();
                assert_eq!(a.source().as_slice(), bytes);
                assert_eq!(b.source().as_slice(), bytes);
                let after = match state {
                    Disabled => Disabled,
                    Unknown => Unknown,
                    _ => Enabled,
                };
                for (k, f) in [v, m].into_iter().enumerate() {
                    assert!(
                        !f.location_accesses.iter().any(|a| a.kind == Write
                            && a.location == Location::Flag(Flag::InterruptEnable))
                    );
                    let next = f.control_flow.fallthrough.unwrap();
                    assert_eq!(next.location.off, 0x300 + bytes.len() as u16);
                    let second = if k == 0 {
                        V30::decode_with_semantics(&[0x90], &next).unwrap().1
                    } else {
                        V30Mz::decode_with_semantics(&[0x90], &next).unwrap().1
                    };
                    let inhibit = k == 0 || ss;
                    wrong[k][0] += usize::from(inhibit != (next.interrupt_state != after));
                    wrong[k][1] += usize::from(
                        inhibit
                            && ss
                            && after == Enabled
                            && next.interrupt_state != InhibitedAfterStackSegmentLoad,
                    );
                    wrong[k][2] += usize::from(
                        second.control_flow.fallthrough.unwrap().interrupt_state != after,
                    );
                }
            }
        }
    }
    assert_eq!(wrong, [[0; 3]; 2]);
}

#[test]
fn v30mz_ei_depends_on_incoming_ie() {
    use v30::{AnalysisPoint, CodeLocation, InterruptState::*};
    let mut wrong = 0;
    for state in [
        Enabled,
        Disabled,
        EnableAfterNextInstruction,
        InhibitedAfterStackSegmentLoad,
    ] {
        for prefix in [&[][..], &[0xf0], &[0xf0; 3], &[0xf0; 7]] {
            let raw = [prefix, &[0xfb]].concat();
            let at = AnalysisPoint::new(CodeLocation { seg: 9, off: 0x100 }, state);
            let f = V30Mz::decode_with_semantics(&raw, &at).unwrap().1;
            let after = f.control_flow.fallthrough.unwrap();
            let want = if state == Disabled {
                EnableAfterNextInstruction
            } else {
                Enabled
            };
            wrong += usize::from(after.interrupt_state != want);
            assert_eq!(after.location.off, 0x100 + raw.len() as u16);
        }
    }
    assert_eq!(wrong, 0);
}

#[test]
fn intel_segments() {
    use i386::{
        AddressSize::*, AnalysisPoint, CodeLocation, Flag, I386Code16, I386Code32,
        InterruptState::*, Location,
    };
    let mut wrong = [0; 2];
    for (op, ss) in segment_transfers(true) {
        for prefix in [&[][..], &[0x66], &[0x67], &[0x64, 0x67, 0x66]] {
            let bytes = [prefix, op.as_slice()].concat();
            for state in [
                Enabled,
                Disabled,
                Unknown,
                EnableAfterNextInstruction,
                InhibitedAfterStackSegmentLoad,
            ] {
                for stack in [Bits16, Bits32] {
                    let at = AnalysisPoint::new(CodeLocation::new(0x29, 0x300), state, stack);
                    let after = match state {
                        Disabled => Disabled,
                        Unknown => Unknown,
                        _ => Enabled,
                    };
                    for wide in [false, true] {
                        let decode = |raw: &[u8], at: &AnalysisPoint| {
                            if wide {
                                I386Code32::decode_with_semantics(raw, at).unwrap()
                            } else {
                                I386Code16::decode_with_semantics(raw, at).unwrap()
                            }
                        };
                        let (op, f) = decode(&bytes, &at);
                        assert_eq!(op.source().as_slice(), bytes);
                        assert!(!f.location_accesses.iter().any(|a| a.kind == Write
                            && a.location == Location::Flag(Flag::InterruptEnable)));
                        let next = f.control_flow.fallthrough.unwrap();
                        assert_eq!(next.location.offset(), 0x300 + bytes.len() as u32);
                        let second = decode(&[0x90], &next).1.control_flow.fallthrough.unwrap();
                        wrong[0] += usize::from(ss != (next.interrupt_state != after));
                        wrong[1] += usize::from(second.interrupt_state != after);
                    }
                }
            }
        }
    }
    assert_eq!(wrong, [0; 2]);
}
