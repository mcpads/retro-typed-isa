//! An ALLEGREX function uses two conditional branches around a JAL.
//! Compare the final observed values, the exact owner/slot graph, and
//! return and argument claims against independently closed concrete paths.
use super::Rows;
use allegrex::{
    Allegrex, AnalysisPoint, GeneralRegister as R, Instruction, Location as L,
    Location::GeneralRegister as G, VfpuPrefixState, decode_word,
};
use program_analysis::{
    ReadyError, RegisterValue,
    calls::{Call, Contract, Error, Function, Violation, verify_allegrex},
    verify_value_paths_with_inputs,
};
use std::cell::Cell;
use typed_isa_core::{PathAction, PathError};

const START: u32 = 0x1000;
const EXTERNAL: u32 = 0x2000;
const VALUE: L = G(R::V0);
type Code = [(u32, Instruction); 11];

fn branch(base: u32, selector: u32, word: u32) -> u32 {
    let opcode = if selector & 4 == 0 { 4 } else { 20 };
    let target = 2 + 2 * (selector & 3);
    (opcode << 26) | (base << 21) | ((target as i32 - word as i32 - 1) as u16 as u32)
}

fn routine(a: u32, b: u32, c: u32) -> Code {
    // NOP, ORI v0,zero,0/1 and XORI v0,v0,1. The frame keeps the
    // entry return address even when the call can run repeatedly.
    let slot = |id: u32| [0, 0x3402_0000, 0x3402_0001, 0x3842_0001][id as usize];
    let words = [
        0x27bd_fff0,
        0xafbf_0000,
        branch(4, a, 2),
        slot(a >> 3),
        0x0c00_0800,
        slot(b),
        branch(5, c, 6),
        slot(c >> 3),
        0x8fbf_0000,
        0x03e0_0008,
        0x27bd_0010,
    ];
    let mut code = std::array::from_fn(|i| {
        let pc = START + 4 * i as u32;
        (pc, decode_word(words[i], pc).unwrap())
    });
    code.rotate_left(((a + 5 * b + 7 * c) % 11) as usize);
    code
}

fn successors(i: u32, a: u32, c: u32) -> Vec<u32> {
    let selector = if i < 4 { a } else { c };
    let likely = selector & 4 != 0;
    let target = 2 + 2 * (selector & 3);
    match i {
        10 => vec![],
        2 | 6 if likely => vec![i + 1, i + 2],
        3 | 7 if likely || target == i + 1 => vec![target],
        3 | 7 => vec![target.min(i + 1), target.max(i + 1)],
        _ => vec![i + 1],
    }
}

fn observed(v: RegisterValue<L>) -> u32 {
    match v {
        RegisterValue::Constant(0) => 1,
        RegisterValue::Constant(1) => 2,
        RegisterValue::Unknown => 3,
        other => panic!("unexpected arrival {other:?}"),
    }
}

// An unsummarized value-path resume loses v0 even if a slot established
// a constant. The read-only architectural zero must remain known.
fn arrivals(code: &Code, a: u32, c: u32, seed: u32) -> [u32; 7] {
    let values = [const { Cell::new(0) }; 7];
    let pc = |i: usize| (code[i].0 - START) / 4;
    verify_value_paths_with_inputs::<Allegrex, _, ()>(
        code,
        AnalysisPoint::new(START, VfpuPrefixState::inactive()),
        &[VALUE, G(R::ZERO)],
        &[(VALUE, seed)],
        (),
        |step, _, before, after| {
            let i = pc(step.index);
            assert_eq!(
                step.slot_owner.map(pc),
                match i {
                    3 | 5 | 7 | 10 => Some(i - 1),
                    _ => None,
                }
            );
            let mut next = step.successors.iter().copied().map(pc).collect::<Vec<_>>();
            next.sort_unstable();
            assert_eq!(next, successors(i, a, c), "outgoing edges at word {i}");
            assert_eq!(before.get(&G(R::ZERO)), RegisterValue::Constant(0));
            match i {
                2 | 4 | 6 | 8 => values[(i / 2 - 1) as usize].set(observed(before.get(&VALUE))),
                3 | 5 | 7 => values[(i / 2 + 3) as usize].set(observed(after.get(&VALUE))),
                _ => {}
            }
            Ok(match i {
                5 => PathAction::ResumeCall,
                10 => PathAction::Exit,
                _ => PathAction::Continue,
            })
        },
    )
    .unwrap();
    values.map(Cell::into_inner)
}

// In addition to the graph observation, require an actual successful
// function proof or exactly the expected failed obligation in this caller.
fn claims(code: &Code, seed: u32, summary: Option<u32>) -> u32 {
    let mut accepted = 0;
    for bit in [0, 1] {
        let args = [(VALUE, bit..=bit)];
        let ret = [(VALUE, RegisterValue::Constant(bit))];
        let result = [(
            VALUE,
            RegisterValue::Constant(u32::from(summary == Some(3))),
        )];
        let incoming = [(VALUE, seed..=seed)];
        let caller = Contract {
            requires: &incoming,
            returns: if summary.is_some() { &ret } else { &[] },
            ..Contract::default()
        };
        let callee = Contract {
            requires: if summary.is_none() { &args } else { &[] },
            preserves: if summary == Some(1) { &[VALUE] } else { &[] },
            returns: if matches!(summary, Some(2 | 3)) {
                &result
            } else {
                &[]
            },
            ..Contract::default()
        };
        let fs = [
            Function::new(START, code, caller),
            Function::external(EXTERNAL, callee),
        ];
        match verify_allegrex(&fs, 16, |_| false) {
            Ok(proof) => {
                assert_eq!(
                    proof.calls(START).unwrap(),
                    [Call {
                        site: 0x1010,
                        target: EXTERNAL,
                        depth: 16
                    }]
                );
                assert_eq!(proof.assumptions().collect::<Vec<_>>(), [EXTERNAL]);
                accepted |= 1 << bit;
            }
            Err(Error::Path {
                entry: START,
                source: PathError::Rejected(i, ReadyError::Policy(v)),
            }) => {
                if summary.is_none() {
                    assert_eq!(code[i].0, 0x1014);
                    assert!(matches!(v, Violation::Argument(EXTERNAL, VALUE)), "{v:?}");
                } else {
                    assert_eq!(code[i].0, 0x1028);
                    assert!(matches!(v, Violation::Result(VALUE)), "{v:?}");
                }
            }
            other => panic!("unexpected proof outcome {other:?}"),
        }
    }
    accepted
}

pub(super) fn compare(rows: &mut Rows) {
    for a in 0..32 {
        for b in 0..4 {
            for c in 0..32 {
                let code = routine(a, b, c);
                for seed in [0, 1] {
                    let mut out = arrivals(&code, a, c, seed).to_vec();
                    out.push(claims(&code, seed, None));
                    out.extend((0..4).map(|id| claims(&code, seed, Some(id))));
                    rows.check("slot-call", &[a, b, c, seed], out);
                }
            }
        }
    }
}
