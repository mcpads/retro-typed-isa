//! Integer opcodes from the Renesas SH-1/SH-2/SH-DSP Software Manual,
//! Appendix A, and SH-4 Software Manual §7.3. Dispatch samples JMP before
//! its slot. Each arm sees the state after that slot, including R0.
use super::Rows;
use program_analysis::{
    ByteSpan,
    RegisterValue::Constant,
    calls::{self, Call, Contract, storage::StackPlacement},
    dispatch::{
        Arm, ArmContract, ArmError, SuperhCalls, SuperhError, SuperhTable, verify_sh2_calls,
        verify_sh4_calls,
    },
    memory::{Policy, StorageWindow},
};
use std::fmt::Debug;

const A: u32 = 0x3000;
const B: u32 = 0x4000;
const C: u32 = 0x4100;
const NOP: u16 = 0x0009;
const RTS: u16 = 0x000b;

fn prefix(slot: u32, challenge: u32) -> [u16; 4] {
    let delay = match slot {
        0 => NOP,
        1 => 0xe280, // MOV #-128,R2
        2 => 0x6023, // MOV R2,R0
        3 => 0x6203, // MOV R0,R2
        4 => 0x6233, // MOV R3,R2
        5 => 0x6253, // MOV R5,R2 (unknown)
        6 => 0xe37f, // MOV #127,R3
        7 => 0x62f3, // MOV R15,R2
        _ => unreachable!(),
    };
    // SHLL2 R0 / MOV.L @(R0,R3),R2 / JMP @R2 / slot
    let mut words = [0x4008, 0x023e, 0x422b, delay];
    match challenge {
        15 => words[0] = 0x4000, // SHLL R0
        16 => words[1] = 0x020e, // base aliases index
        17 => words[1] = 0x022e, // base aliases destination
        18 => words[2] = 0x432b, // JMP @R3
        19 => words[3] = 0xef07, // MOV #7,R15
        20 => words[3] = 0xe807, // MOV #7,R8
        _ => {}
    }
    words
}

// Start with independent bytes and declared destinations. Some challenges
// change a single side; others deliberately agree on an illegal target.
fn table(mode: u32, challenge: u32) -> (Vec<u8>, Vec<u32>) {
    let mut bytes = vec![0, 0, 0x30, 0, 0, 0, 0x40, 0, 0, 0, 0x30, 0];
    let mut destinations = vec![A, B, A];
    match challenge {
        6 => destinations.swap(0, 1),
        8 => destinations.truncate(2),
        9 => {
            bytes.truncate(8);
            destinations.truncate(2);
        }
        26 => {
            bytes.clear();
            destinations.clear();
        }
        27 | 28 => {
            bytes[7] = if challenge == 27 { 2 } else { 1 };
            destinations[1] = B + u32::from(bytes[7]);
        }
        _ => {}
    }
    if (mode != 0) != (challenge == 5) {
        for word in bytes.chunks_exact_mut(4) {
            word.reverse();
        }
    }
    if challenge == 7 {
        bytes.pop();
    }
    (bytes, destinations)
}

fn observe<L: Copy + Eq>(p: &SuperhCalls<L>, r: impl Fn(u8) -> L) -> Vec<u32> {
    let arms = p.arms();
    assert_eq!(arms.roots(), &[A, B]);
    let proof = arms.proof();
    assert_eq!(
        proof.calls(B).unwrap(),
        &[Call {
            site: B + 2,
            target: C,
            depth: 4
        }]
    );
    let mut read = 0;
    let mut written = 0;
    for i in 0..16 {
        read |= u32::from(p.reads_input(r(i))) << i;
        written |= u32::from(p.may_write(r(i))) << i;
    }
    let mut out = vec![1, p.jump(), read, written, arms.peak()];
    for (entry, local) in [(A, 0), (B, 4), (C, 4)] {
        let usage = proof.stack(entry).unwrap();
        assert_eq!(usage.local(), local);
        out.push(usage.bound().unwrap());
    }
    // A zero argument differs from an unknown argument. A fourth selector
    // also checks the upper bound for both the table and its argument facts.
    for selector in 0..4 {
        for reg in [1, 5, 8, 15] {
            assert_eq!(p.arm_input(selector, r(reg)), None);
        }
        let values = [0, 2, 3].map(|i| p.arm_input(selector, r(i)));
        let mut known = 0;
        for (i, value) in [0, 2, 3].into_iter().zip(values) {
            known |= u32::from(value.is_some()) << i;
        }
        let destination = p.destination(selector);
        assert_ne!(destination, Some(0));
        out.extend([destination.unwrap_or(0), known]);
        out.extend(values.map(Option::unwrap_or_default));
    }
    assert_eq!(p.destination(u32::MAX), None);
    assert_eq!(p.arm_input(u32::MAX, r(0)), None);
    out
}

fn sample<I, R, L: Copy + Eq + Debug, F: Debug>(
    [mode, slot, challenge]: [u32; 3],
    decode: impl Fn(u16) -> I,
    register: impl Fn(u8) -> R,
    location: impl Fn(R) -> L,
    verify: impl Fn(
        &[(u32, I)],
        SuperhTable<'_, R>,
        &[Arm<'_, I, L>],
        &ArmContract<'_, L>,
    ) -> Result<SuperhCalls<L>, SuperhError<F, L>>,
) -> Vec<u32> {
    let r = |i| location(register(i));
    let code = |start, words: &[u16]| {
        (start..)
            .step_by(2)
            .zip(words.iter().copied().map(&decode))
            .collect::<Vec<_>>()
    };
    let start = code(0x1000, &prefix(slot, challenge));
    let a = code(A, &[RTS, 0xe107]); // MOV #7,R1 in the return slot
    // STS.L PR,@-R15 / BSR (0x4002 + 4 + 2*125) / slot / LDS.L @R15+,PR
    let b = code(
        B,
        &[
            0x4f22,
            0xb07d,
            if challenge == 21 { 0xe807 } else { NOP },
            if challenge == 24 { NOP } else { 0x4f26 },
            RTS,
            NOP,
        ],
    );
    // Save R8, overwrite it, restore it. The nested peak includes B's PR.
    let c = code(
        C,
        &[
            0x2f86,
            0xe800,
            0x68f6,
            RTS,
            if challenge == 22 { 0xe106 } else { 0xe107 },
        ],
    );
    let requires_a = [(r(0), 0..=0)];
    let requires_b = match challenge {
        1 => vec![(r(0), 4..=4)],
        2 => vec![(r(2), B..=B)],
        3 => vec![(r(3), 0x2000..=0x2000)],
        _ => vec![],
    };
    let preserves = [r(8)];
    let returns = [(r(1), Constant(7))];
    let arm = |entry, code, requires| Arm {
        entry,
        code,
        contract: Contract {
            requires,
            preserves: &preserves,
            returns: &returns,
            ..Default::default()
        },
    };
    let arms = [
        arm(C, &c, &[][..]),
        arm(B, &b, &requires_b),
        arm(A, &a, if challenge == 4 { &requires_a } else { &[] }),
    ];
    let base = match challenge {
        11 => 0x2002,
        12 => 0x1004,
        13 => B,
        14 => 0xffff_fffc,
        _ => 0x2000,
    };
    let base_register = register(match challenge {
        16 => 0,
        17 => 2,
        25 => 5,
        _ => 3,
    });
    let (bytes, destinations) = table(mode, challenge);
    let table = SuperhTable {
        base_register,
        base,
        bytes: &bytes,
        destinations: &destinations,
    };
    let readable_bytes = match challenge {
        10 => 11, // last byte missing
        14 => 4,  // from 0xffff_fffc to the limit of the address space
        _ => 12,
    };
    let contract = ArmContract {
        alignment: 4,
        stack_limit: if challenge == 23 { 4 } else { 8 },
        placement: StackPlacement {
            sp: 0x8000,
            allocation: ByteSpan::new(0x7ff8, 8).unwrap(),
            windows: &[StorageWindow {
                logical: ByteSpan::ALL,
                space: 0,
                offset: 0,
            }],
            protected: &[],
        },
        preserves: &preserves,
        returns: &[(r(1), 7)],
        memory: Policy {
            readable: &[ByteSpan::new(base, readable_bytes).unwrap()],
            ..Default::default()
        },
    };
    match verify(&start, table, &arms, &contract) {
        Ok(p) => observe(&p, r),
        Err(error) => {
            rejected(challenge, slot, &error, r);
            vec![0]
        }
    }
}

fn rejected<F: Debug, L: Debug + Eq>(
    challenge: u32,
    slot: u32,
    error: &SuperhError<F, L>,
    r: impl Fn(u8) -> L,
) {
    use SuperhError::*;
    use calls::Violation;
    use program_analysis::ReadyError;
    use typed_isa_core::PathError;
    let reason = match challenge {
        1..=3 => matches!(error, Arms(ArmError::Argument { route: 1, entry: B, location })
            if *location == r([0, 2, 3][challenge as usize - 1])),
        // MOV R2,R0 gives a nonzero R0 on both routes to A. Either
        // witness then suffices, otherwise only the second visit fails.
        4 => matches!(error, Arms(ArmError::Argument { route, entry: A, location })
            if *location == r(0) && (*route == 2 || slot == 2 && *route == 0)),
        5 | 6 => matches!(error, Destination { selector: 0, actual }
            if *actual == if challenge == 5 { 0x0030_0000 } else { A }),
        7 | 8 | 11..=14 | 26 => matches!(error, Placement),
        10 => matches!(error, Read(2)),
        15 => matches!(error, Instruction(0x1000)),
        16 | 17 | 25 => matches!(error, Instruction(0x1002)),
        18 => matches!(error, Instruction(0x1004)),
        19 => matches!(error, Instruction(0x1006)),
        20 => matches!(error, Preserve(location) if *location == r(8)),
        21 | 22 | 24 => match error {
            Arms(ArmError::Calls(calls::Error::Path {
                entry,
                source: PathError::Rejected(_, ReadyError::Policy(why)),
            })) => match (challenge, *entry, why) {
                (21, B, Violation::Preservation(reg)) => *reg == r(8),
                (22, C, Violation::Result(reg)) => *reg == r(1),
                (24, B, Violation::Link | Violation::Stack(4)) => true,
                _ => false,
            },
            _ => false,
        },
        23 => matches!(error, Arms(ArmError::Storage(_))),
        27 => matches!(error, Arms(ArmError::Missing(0x4002))),
        28 => matches!(
            error,
            Destination {
                selector: 1,
                actual: 0x4001
            }
        ),
        _ => true,
    };
    assert!(reason, "challenge {challenge}, slot {slot}: {error:?}");
}

pub(super) fn compare(rows: &mut Rows) {
    use sh4::{FpscrState, FpuPrecision::*, FpuTransferSize, GeneralRegisterLocation::Primary};
    for mode in 0..5 {
        for slot in 0..8 {
            let last = if slot == 0 { 28 } else { 4 };
            for challenge in 0..=last {
                let key = [mode, slot, challenge];
                let observed = if mode == 0 {
                    sample(
                        key,
                        |word| sh2::decode_word(word).unwrap(),
                        |i| sh2::Register::new(i).unwrap(),
                        sh2::Location::Register,
                        verify_sh2_calls,
                    )
                } else {
                    let fpscr = FpscrState::new(
                        if mode < 3 { Single } else { Double },
                        if mode % 2 == 1 {
                            FpuTransferSize::Single
                        } else {
                            FpuTransferSize::Pair
                        },
                    );
                    sample(
                        key,
                        |word| sh4::decode_word(word, fpscr).unwrap(),
                        |i| sh4::Register::new(i).unwrap(),
                        |r| sh4::Location::General(Primary(r)),
                        |code, table, arms, contract| {
                            verify_sh4_calls(code, fpscr, table, arms, contract)
                        },
                    )
                };
                rows.check("superh-dispatch", &key, observed);
            }
        }
    }
}
