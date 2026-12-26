//! MIPS32 Volume II BEQ and BEQL. Compare the analysis with the set
//! of reachable (block, bit) pairs. All conditional arms are considered,
//! independently of prior branch outcomes. No convergence limit is needed.
use allegrex::{
    Allegrex, AnalysisPoint, GeneralRegister as R, Location::GeneralRegister as G, VfpuPrefixState,
    decode_word,
};
use program_analysis::{
    ReadyError, RegisterAnalysis, ValuePathError, verify_value_paths_with_inputs,
};
use typed_isa_core::{
    PathAction::{Continue, Exit},
    PathError,
};

#[derive(Clone, Copy, Debug)]
struct Branch {
    target: usize,
    likely: bool,
    set: Option<usize>,
}

fn closure(program: &[Branch; 3]) -> [[bool; 2]; 4] {
    let mut reached = [[false; 2]; 4];
    let mut work = vec![(0usize, 0usize)];
    while let Some((block, old)) = work.pop() {
        if std::mem::replace(&mut reached[block][old], true) || block == 3 {
            continue;
        }
        let b = program[block];
        let written = b.set.unwrap_or(old);
        work.push((b.target, written));
        work.push((block + 1, if b.likely { old } else { written }));
    }
    reached
}

#[test]
fn all_three_branch_loops_and_joins_preserve_exactly_the_unanimous_bits() {
    let bit = G(R::V0);
    let entry = AnalysisPoint::new(0, VfpuPrefixState::unknown());
    // Four targets × mandatory or taken-only × keep, clear or set.
    // 13,824 routines, including self-loops, backedges and shared targets.
    for id in 0..24usize.pow(3) {
        let program = [id, id / 24, id / 576].map(|n| Branch {
            target: n % 4,
            likely: n / 4 % 2 == 1,
            set: [None, Some(0), Some(1)][n / 8 % 3],
        });
        let expected = closure(&program);
        let mut code = Vec::with_capacity(8);
        for (j, b) in program.iter().enumerate() {
            let pc = j as u32 * 8;
            let displacement = (b.target as i32 * 2 - j as i32 * 2 - 1) as u16;
            let branch = if b.likely { 0x5000_0000 } else { 0x1000_0000 };
            let word = branch | ((4 + j as u32) << 21) | u32::from(displacement);
            let slot = b.set.map_or(0, |n| 0x3402_0000 | n as u32);
            code.push((pc, decode_word(word, pc).unwrap()));
            code.push((pc + 4, decode_word(slot, pc + 4).unwrap()));
        }
        code.extend([
            (24, decode_word(0x03e0_0008, 24).unwrap()),
            (28, decode_word(0, 28).unwrap()),
        ]);
        // Alternate the inventory direction so discovery indices cannot
        // accidentally act as original instruction indices.
        let reversed = id % 2 == 1;
        if reversed {
            code.reverse();
        }
        let index = |i| if reversed { 7 - i } else { i };
        let facts =
            RegisterAnalysis::<Allegrex>::analyze_with_inputs(&code, entry, &[bit], &[(bit, 0)])
                .unwrap();
        for node in 0..8 {
            let i = index(facts.graph().input_index(node).unwrap());
            let value = match expected[i / 2] {
                [true, false] => Some(0),
                [false, true] => Some(1),
                [true, true] => None,
                _ => unreachable!("the fallthrough chain reaches every block"),
            };
            assert_eq!(
                facts.before(node, &bit).unwrap().constant,
                value,
                "id={id} input={i}"
            );
        }
        for claim in 0..=1 {
            let result = verify_value_paths_with_inputs::<Allegrex, _, _>(
                &code,
                entry,
                &[bit],
                &[(bit, 0)],
                (),
                |step, _, _, after| {
                    if step.index != index(7) {
                        return Ok(Continue);
                    }
                    if after.get(&bit).constant() == Some(claim as u32) {
                        Ok(Exit)
                    } else {
                        Err(())
                    }
                },
            );
            let proven = match result {
                Ok(()) => true,
                Err(ValuePathError::Path(PathError::Rejected(i, ReadyError::Policy(()))))
                    if i == index(7) =>
                {
                    false
                }
                other => panic!("unexpected result {other:?} for id={id}"),
            };
            assert_eq!(proven, !expected[3][1 - claim], "id={id} claim={claim}");
        }
    }
}
