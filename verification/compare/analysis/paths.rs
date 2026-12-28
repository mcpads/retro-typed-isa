//! Observe the last input at each program point. Lean computes the set of
//! reachable (block, bit) pairs, without reusing a Rust visitation order.
use super::Rows;
use allegrex::{Allegrex, AnalysisPoint, VfpuPrefixState};
use program_analysis::RegisterProfile;
use psx_r3000a::PsxR3000A;
use std::cell::Cell;
use typed_isa_core::{FlowGraph, PathAction, PathError, PathPolicy};

fn invert(bits: u32) -> u32 {
    ((bits & 1) << 1) | ((bits & 2) >> 1)
}

fn arrivals(a: u32, b: u32, flip: bool) -> [u32; 4] {
    let mut words = [0, 0, 0, 0, 0x03e0_0008, 0]; // JR ra, NOP
    for (i, op) in [(0, a), (2, b)] {
        let target = op % 3 * 2;
        let branch = if op / 3 % 2 == 0 {
            0x1080_0000
        } else {
            0x5080_0000
        };
        words[i] = branch | u32::from((target as i32 - i as i32 - 1) as u16);
        // NOP, ORI v0,zero,0/1 or XORI v0,v0,1. Model an independent
        // state bit at entry and optionally complement it on backedges.
        words[i + 1] = [0, 0x3402_0000, 0x3402_0001, 0x3842_0001][(op / 6) as usize];
    }
    let mut code: [_; 6] = std::array::from_fn(|i| {
        let pc = i as u32 * 4;
        (pc, allegrex::decode_word(words[i], pc).unwrap())
    });
    code.rotate_left(((a + 3 * b) % 6) as usize);
    let at = |i: usize| (code[i].0 / 4) as usize;
    let entry = AnalysisPoint::new(0, VfpuPrefixState::inactive());
    let refine = |from, to, state: &mut u32| {
        if at(to) < at(from) {
            *state = invert(*state);
        }
    };
    let run = |exact: bool| {
        let last = [const { Cell::new(0) }; 6];
        let result = FlowGraph::<Allegrex>::verify_paths_with_policy(
            &code,
            entry,
            Allegrex::slot,
            1u32,
            |old, new| (!exact).then_some(old | new),
            PathPolicy {
                indirect: &[],
                refine: flip.then_some(&refine),
            },
            |step, state| {
                let pc = at(step.index);
                assert_eq!(step.slot_owner.map(at), (pc % 2 == 1).then(|| pc - 1));
                last[pc].set(*state);
                match words[pc] {
                    0x3402_0000 => *state = 1,
                    0x3402_0001 => *state = 2,
                    0x3842_0001 => *state = invert(*state),
                    _ => (),
                }
                Ok::<_, ()>(if pc == 5 {
                    PathAction::Exit
                } else {
                    PathAction::Continue
                })
            },
        );
        match result {
            Ok(()) => {
                let values = last.map(Cell::into_inner);
                for i in [0, 2, 4] {
                    assert_eq!(values[i], values[i + 1]);
                    assert!((1..=3).contains(&values[i]));
                }
                Some([values[0], values[2], values[4]])
            }
            Err(PathError::Conflict(_)) if exact => None,
            Err(e) => panic!("unexpected path error {e:?}"),
        }
    };
    let states = run(false).unwrap();
    let exact = run(true);
    if let Some(bits) = exact {
        assert_eq!(bits, states);
    }
    [exact.is_some().into(), states[0], states[1], states[2]]
}

fn exits(k: [u32; 3], expected: &[u32]) {
    let mut code: [_; 6] = std::array::from_fn(|i| {
        let pc = 4 * i as u32;
        let word = if i % 2 == 1 {
            0
        } else {
            match k[i / 2] {
                0 => 0x03e0_0008,                         // JR ra
                j @ 1..=3 => 0x0800_0000 | ((j - 1) * 2), // J
                7 => 0x0c00_0100,                         // JAL outside the routine
                b => 0x1080_0000 | u32::from((2 * (b - 4) as i32 - i as i32 - 1) as u16),
            }
        };
        (pc, psx_r3000a::decode_word(word, pc).unwrap())
    });
    code.reverse();
    let result = FlowGraph::<PsxR3000A>::verify_paths(
        &code,
        0,
        |_, _| true,
        (),
        |step, _| {
            Ok::<_, ()>(match step.slot_owner.map(|i| k[code[i].0 as usize / 8]) {
                Some(0) => PathAction::Exit,
                Some(7) => PathAction::ResumeCall,
                _ => PathAction::Continue,
            })
        },
    );
    let facts = |i: usize| expected[1 + code[i].0 as usize / 8];
    assert_eq!(expected.len(), 4);
    match result {
        Ok(()) => assert_eq!(expected[0], 0, "{k:?}"),
        Err(PathError::Unreachable(i)) => assert_eq!((expected[0], facts(i) & 1), (1, 0), "{k:?}"),
        Err(PathError::NoExit(i)) => assert_eq!((expected[0], facts(i)), (2, 1), "{k:?}"),
        Err(e) => panic!("{k:?} {e:?}"),
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for a in 0..24 {
        for b in 0..24 {
            for flip in 0..2 {
                rows.check("path-input", &[a, b, flip], arrivals(a, b, flip == 1));
            }
        }
    }
    for a in 0..8 {
        for b in 0..8 {
            for c in 0..4 {
                let k = [a, b, c];
                exits(k, &rows.expected("path-exit", &k));
            }
        }
    }
}
