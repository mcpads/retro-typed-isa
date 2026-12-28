//! Observe IE/IF and immediate maskable recognition separately.
//! The restored stack word is unknown to Rust. Compare the union
//! of both flag values in the independent Lean execution.
use super::Rows;
use typed_isa_core::StaticSemantics;

fn mask(bit: Option<bool>) -> u32 {
    match bit {
        Some(false) => 1,
        Some(true) => 2,
        None => 3,
    }
}

fn key(raw: &[u8]) -> u32 {
    raw.iter().fold(0, |word, b| word * 256 + u32::from(*b))
}

fn trace<P: Copy>(
    rows: &mut Rows,
    profile: u32,
    initial: u32,
    at: P,
    step: impl Fn(&[u8], P) -> (P, [u32; 2]),
) {
    let mut ops: Vec<&[u8]> = vec![
        &[0x90],
        &[0xfa],
        &[0xfb],
        &[0x9d],
        &[0x8e, 0xd0],
        &[0x17],
        &[0x8e, 0xd8],
        &[0x1f],
        &[0x8c, 0xc0],
        &[0x8c, 0xd0],
        &[0x8c, 0xc8],
        &[0xc4, 0],
        &[0xc5, 0],
    ];
    if profile >= 2 {
        ops.push(&[0x0f, 0xb2, 0]);
    }
    for &a in &ops {
        let (one, x) = step(a, at);
        for &b in &ops {
            let (two, y) = step(b, one);
            let (_, z) = step(&[0x90], two);
            rows.check(
                "interrupts",
                &[profile, initial, key(a), key(b)],
                x.into_iter().chain(y).chain(z),
            );
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    {
        use v30::{AnalysisPoint, CodeLocation, InterruptState::*, V30};
        for profile in 0..2 {
            for (i, state) in [Disabled, Enabled, Unknown].into_iter().enumerate() {
                let start = AnalysisPoint::new(
                    CodeLocation {
                        seg: 0x45,
                        off: 0x2000,
                    },
                    state,
                );
                trace(rows, profile, i as u32, start, |raw, at| {
                    let facts = if profile == 0 {
                        V30::decode_with_semantics(raw, &at).unwrap().1
                    } else {
                        v30mz::V30Mz::decode_with_semantics(raw, &at).unwrap().1
                    };
                    let next = facts.control_flow.fallthrough.unwrap();
                    assert_eq!(next.location.off, at.location.off + raw.len() as u16);
                    let state = next.interrupt_state;
                    (
                        next,
                        [mask(state.enable_flag()), mask(state.accepts_maskable())],
                    )
                });
            }
        }
    }
    {
        use i386::{
            AddressSize::*, AnalysisPoint, CodeLocation, I386Code16, I386Code32, InterruptState::*,
        };
        for profile in 2..4 {
            for (i, state) in [Disabled, Enabled, Unknown].into_iter().enumerate() {
                let stack = if profile == 2 { Bits32 } else { Bits16 };
                let start = AnalysisPoint::new(CodeLocation::new(0x28, 0x2000), state, stack);
                trace(rows, profile, i as u32, start, |raw, at| {
                    let facts = if profile == 2 {
                        I386Code16::decode_with_semantics(raw, &at).unwrap().1
                    } else {
                        I386Code32::decode_with_semantics(raw, &at).unwrap().1
                    };
                    let next = facts.control_flow.fallthrough.unwrap();
                    assert_eq!(
                        next.location.offset(),
                        at.location.offset() + raw.len() as u32
                    );
                    let state = next.interrupt_state;
                    (
                        next,
                        [mask(state.enable_flag()), mask(state.accepts_maskable())],
                    )
                });
            }
        }
    }
}
