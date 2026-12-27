//! The R30xx link is saved in a private word. Every load of RA has an
//! independent delay instruction. Unconditional JAL sites sample their
//! arguments and frame depths after their slots.
use super::Rows;
use program_analysis::{
    ReadyError,
    RegisterValue::UnsignedRange,
    calls::{Contract, Error, Function, Violation as V, verify_psx},
};
use psx_r3000a::{Instruction as I, Location::Gpr, Register as R};
use typed_isa_core::PathError;

const RET: I = I::Jr { rs: R::RA };
fn sp(n: i16) -> I {
    I::Addiu {
        rt: R::SP,
        rs: R::SP,
        immediate: n,
    }
}
fn address(i: u32) -> u32 {
    0x100 + 128 * i
}
fn place(base: u32, ops: impl IntoIterator<Item = I>) -> Vec<(u32, I)> {
    ops.into_iter()
        .enumerate()
        .map(|(i, op)| (base + 4 * i as u32, op))
        .collect()
}

fn body(i: u32, pattern: u32) -> Vec<(u32, I)> {
    let bytes = 8 * (i as i16 + 1);
    let mut ops = vec![
        sp(-bytes),
        I::Sw {
            rt: R::RA,
            base: R::SP,
            offset: bytes - 4,
        },
    ];
    let call = |j| I::Jal { target: address(j) };
    match pattern {
        0 => {}
        1..=5 => ops.extend([call(pattern - 1), I::nop()]),
        6 => ops.extend([call(1), I::nop(), call(1), sp(-8), sp(8)]),
        7 => ops.extend([call(2), I::nop(), call(3), sp(-8), sp(8)]),
        _ => unreachable!(),
    }
    ops.extend([
        I::Lw {
            rt: R::RA,
            base: R::SP,
            offset: bytes - 4,
        },
        sp(bytes),
        RET,
        I::nop(),
    ]);
    place(address(i), ops)
}

fn graph(patterns: [u32; 3], reverse: bool) -> Vec<u32> {
    let code = [0, 1, 2].map(|i| body(i, patterns[i as usize]));
    let mut functions = [0, 1, 2]
        .map(|i| Function::new(address(i), &code[i as usize], Contract::default()))
        .to_vec();
    // The unused external assumption is visible globally, never via reachability.
    for i in [3, 5] {
        functions.push(Function::external(address(i), Contract::default()));
    }
    if reverse {
        functions.reverse();
    }
    let proof = match verify_psx(&functions, 8, |_| false) {
        Ok(p) => p,
        // A self-call enters the same inventory. Its continuation can
        // fail reachability before any bottom-up cycle check. Independent
        // failures in other bodies have no required diagnostic order.
        Err(Error::Recursion) => {
            assert!(!patterns.contains(&5));
            return vec![0];
        }
        Err(Error::Path {
            entry,
            source: PathError::Unreachable(i),
        }) => {
            let index = (0..3).position(|j| address(j) == entry).unwrap();
            assert!(matches!(code[index][i-2].1,I::Jal{target} if target==entry));
            return vec![0];
        }
        Err(Error::Path {
            entry,
            source: PathError::Rejected(i, ReadyError::Policy(V::Target(t))),
        }) => {
            assert_eq!(t, address(4));
            let index = (0..3).position(|j| address(j) == entry).unwrap();
            assert!(matches!(code[index][i-1].1,I::Jal{target} if target==t));
            return vec![0];
        }
        Err(e) => panic!("unexpected graph rejection {patterns:?} {e:?}"),
    };
    assert!(proof.assumptions().eq([address(3), address(5)]));
    assert!(proof.reachable(address(3)).is_none());
    assert!(proof.stack(address(3)).is_none());
    let index = |pc| (0..=3).find(|&i| address(i) == pc).unwrap();
    let mut out = vec![1];
    for pc in [0, 1, 2].map(address) {
        let s = proof.stack(pc).unwrap();
        if let Some(v) = s.bound() {
            assert_eq!(v, s.checked());
        }
        let reach = proof.reachable(pc).unwrap().map(index).collect::<Vec<_>>();
        out.extend([
            s.local(),
            s.checked(),
            u32::from(s.bound().is_some()),
            reach.len() as u32,
        ]);
        out.extend(reach);
        let calls = proof.calls(pc).unwrap();
        out.push(calls.len() as u32);
        for call in calls {
            out.extend([index(call.target), call.depth]);
        }
    }
    out
}

fn interval(i: u32) -> (u32, u32) {
    [(0, 0), (0, 1), (1, 2), (0, 2), (2, 2)][i as usize]
}

fn chain(i: u32, j: u32, k: u32, preserved: bool, bytes: u32) -> bool {
    let (lo, hi) = interval(i);
    let (min, max) = interval(j);
    let (a, b) = interval(k);
    let caller = place(
        0,
        [
            sp(-16),
            I::Sw {
                rt: R::RA,
                base: R::SP,
                offset: 4,
            },
            I::Jal { target: 64 },
            I::nop(),
            I::Jal { target: 128 },
            I::Addu {
                rd: R::A0,
                rs: R::V0,
                rt: R::ZERO,
            },
            I::Lw {
                rt: R::RA,
                base: R::SP,
                offset: 4,
            },
            sp(16),
            RET,
            I::nop(),
        ],
    );
    let callee = place(
        128,
        [
            RET,
            I::Addiu {
                rt: R::V0,
                rs: R::A0,
                immediate: 1,
            },
        ],
    );
    let keep = [Gpr(R::S0)];
    let output = |min, max| (Gpr(R::V0), UnsignedRange { min, max });
    let result = verify_psx(
        &[
            Function::new(
                0,
                &caller,
                Contract {
                    returns: &[output(a + 1, b + 1)],
                    preserves: &keep,
                    ..Contract::default()
                },
            ),
            Function::external(
                64,
                Contract {
                    returns: &[output(lo, hi)],
                    preserves: if preserved { &keep } else { &[] },
                    stack_arguments: bytes,
                    ..Contract::default()
                },
            ),
            Function::new(
                128,
                &callee,
                Contract {
                    requires: &[(Gpr(R::A0), min..=max)],
                    returns: &[output(min + 1, max + 1)],
                    preserves: &keep,
                    ..Contract::default()
                },
            ),
        ],
        8,
        |_| false,
    );
    match result {
        Ok(proof) => {
            assert!(proof.stack(0).unwrap().bound().is_none());
            true
        }
        Err(Error::Path {
            entry: 0,
            source: PathError::Rejected(_, ReadyError::Policy(reason)),
        }) => {
            // Several promises can fail together. Only a violated one is admissible.
            match reason {
                V::Argument(128, Gpr(R::A0)) => assert!(lo < min || hi > max),
                V::Result(Gpr(R::V0)) => assert!(min < a || max > b),
                V::Preservation(Gpr(R::S0)) => assert!(!preserved),
                V::Link => assert!(bytes > 4),
                other => panic!("unexpected caller violation {other:?}"),
            }
            false
        }
        Err(e) => panic!("unexpected function error {e:?}"),
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for a in 0..8 {
        for b in 0..8 {
            for c in 0..8 {
                let input = [a, b, c];
                let forward = graph(input, false);
                assert_eq!(forward, graph(input, true));
                rows.check("dependency", &input, forward);
            }
        }
    }
    for i in 0..5 {
        for j in 0..5 {
            for k in 0..5 {
                for saved in [false, true] {
                    for args in [0, 8] {
                        rows.check(
                            "interface",
                            &[i, j, k, u32::from(saved), args],
                            [u32::from(chain(i, j, k, saved, args))],
                        );
                    }
                }
            }
        }
    }
}
