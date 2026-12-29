//! Both programs can branch past a repeat, its following store and a
//! carry test. Derive policy probes from the program inputs, never from
//! the addresses reported by the analysis.
use super::Rows;
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{CertificateError, Policy, Reason, Violation, block::RepeatProfile},
};
use std::hash::Hash;
use typed_isa_core::{AccessKind, LocatedPoint};
use w65c816::{AnalysisPoint, CodeLocation, CpuMode, Location, W65C816M8X8, W65C816M8X16};

struct Probes {
    destination: u32,
    continuation: u32,
    last_read: u32,
    // Last payload write or the store after the shortest search.
    other_write: u32,
}

// A malformed invariant or an unresolved address must not count as a
// correct denial on a negative permission probe.
fn permission(result: Result<(), CertificateError>, p: &Policy<'_>) -> u32 {
    let Err(e) = result else { return 1 };
    let CertificateError::Obligation(Violation::Operand {
        input,
        kind,
        reason,
        ..
    }) = e
    else {
        panic!("unexpected repeat failure {e:?}");
    };
    match (input, kind, reason) {
        (2, AccessKind::Read, Reason::Outside { bytes }) => {
            assert_eq!(bytes.first(), bytes.last());
            assert!(!p.readable.iter().any(|r| r.contains(bytes)));
        }
        (2 | 3, AccessKind::Write, Reason::Outside { .. }) => assert!(p.writable.is_empty()),
        (2 | 3, AccessKind::Write, Reason::Protected { region: 0, address }) => {
            assert_eq!(p.protected, [ByteSpan::new(address, 1).unwrap()]);
        }
        _ => panic!("unexpected repeat failure {e:?}"),
    }
    0
}

fn observe<S>(base: RegisterAnalysis<S>, regs: &[S::Location], probes: Probes) -> Vec<u32>
where
    S: RepeatProfile,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    let facts = base.with_guarded_repeats().unwrap();
    let base = facts.ordinary();
    // Both jumps target the external exit, leaving a single internal
    // chain and the repeat's structural self-edge.
    for i in 0..6 {
        assert_eq!(base.graph().input_index(i), Some(i));
        assert_eq!(facts.reachable(i), facts.flags_before(i).unwrap() != 0);
    }
    let branch = |i| facts.branch_taken(i).map_or(2, u32::from);
    let mut actual = vec![
        branch(1),
        facts.reachable(2).into(),
        facts.blocks(2).unwrap().len() as u32,
        facts.reachable(3).into(),
        branch(4),
        facts.reachable(5).into(),
        probes.destination,
        probes.continuation,
        probes.last_read,
        probes.other_write,
    ];

    let cert = facts.certificate();
    let all = [ByteSpan::new(0, 1 << 24).unwrap()];
    let grant = Policy {
        readable: &all,
        writable: &all,
        protected: &[],
    };
    let mut check = |p: Policy<'_>| {
        actual.push(permission(facts.verify_memory(&p).map_err(Into::into), &p));
        actual.push(permission(cert.check(base, &p), &p));
    };
    check(grant);
    check(Policy {
        readable: &[],
        ..grant
    });
    check(Policy {
        writable: &[],
        ..grant
    });
    for at in [probes.destination, probes.continuation] {
        check(Policy {
            protected: &[ByteSpan::new(at, 1).unwrap()],
            ..grant
        });
    }
    let next = probes.last_read + 1;
    let reads = [
        ByteSpan::new(0, probes.last_read),
        ByteSpan::new(next, (1 << 24) - next),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    check(Policy {
        readable: &reads,
        ..grant
    });
    check(Policy {
        protected: &[ByteSpan::new(probes.other_write, 1).unwrap()],
        ..grant
    });

    for i in [2, 3] {
        let mut claim = cert.clone();
        claim.states[i].clear();
        let result = claim.check(base, &grant);
        if let Err(e) = result {
            assert_eq!(
                e,
                CertificateError::MissingSuccessor {
                    input: i - 1,
                    successor: i
                }
            );
        }
        actual.push(result.is_ok().into());
    }
    // B (Z80) and full C (W65C816) are needed to bound a repeat.
    // The following store does not need the count for its address.
    for start in [3, 2] {
        let mut claim = cert.clone();
        for state in claim.states[start..].iter_mut().flatten() {
            state.values[0] = None;
        }
        let result = claim.check(base, &grant);
        if let Err(e) = result {
            assert_eq!(
                e,
                CertificateError::Obligation(Violation::Operand {
                    input: 2,
                    operand: 0,
                    kind: AccessKind::Read,
                    reason: Reason::Address(Error::Unresolved),
                })
            );
        }
        actual.push(result.is_ok().into());
    }
    // Marginal value sets alone would miss e.g. a crossed CPIR count and HL.
    let mut tuples = cert.states[3]
        .iter()
        .map(|s| {
            let mut tuple = vec![u32::from(s.flags >> 1 & 1)];
            tuple.extend(s.values[..regs.len()].iter().map(|v| v.unwrap()));
            tuple
        })
        .collect::<Vec<_>>();
    tuples.sort_unstable();
    tuples.dedup();
    actual.push(tuples.len() as u32);
    actual.extend(tuples.into_iter().flatten());
    if facts.reachable(3) {
        for reg in regs {
            let values = facts.values_before(3, reg).unwrap();
            assert_eq!(facts.values_after(2, reg).unwrap(), values);
            actual.push(values.len() as u32);
            actual.extend(values);
        }
    }
    actual
}

fn zilog(op: u16, bc: u16, p: u8) -> Vec<u32> {
    use z80::{ByteRegister::*, Location::ByteRegister as R, Z80};
    let search = op & 1 != 0;
    let decode = |bytes: &[u8]| z80::decode_bytes(bytes).unwrap().into_instruction();
    let code = [
        (0x8000, decode(&[0xfe, 1])), // CP 1
        (0x8002, decode(&[0x28, 6])), // JR Z,exit
        (0x8004, decode(&op.to_be_bytes())),
        (0x8006, decode(&[if search { 0x77 } else { 0x12 }])), // LD (HL)/(DE),A
        (0x8007, decode(&[0x38, 1])),                          // JR C,exit
        (0x8009, decode(&[0])),
    ];
    let regs = [B, C, H, L, D, E, A].map(R);
    let mut inputs = regs[..6]
        .iter()
        .copied()
        .zip([0, bc.into(), 255, 255, 0, 0])
        .collect::<Vec<_>>();
    if p != 3 {
        inputs.push((R(A), p.into()));
    }
    let base = RegisterAnalysis::<Z80>::analyze_with_inputs(&code, 0x8000, &regs, &inputs).unwrap();
    let advance = |start: u16, n| {
        u32::from(if op & 8 == 0 {
            start.wrapping_add(n)
        } else {
            start.wrapping_sub(n)
        })
    };
    observe(
        base,
        &regs[..6],
        Probes {
            destination: 0,
            continuation: advance(if search { 0xffff } else { 0 }, bc),
            last_read: advance(0xffff, bc - 1),
            other_write: if search {
                advance(0xffff, 1)
            } else {
                advance(0, bc - 1)
            },
        },
    )
}

fn wdc<S>(mode: CpuMode, op: u8, ring: u32, c: u32, p: u8) -> Vec<u32>
where
    S: RepeatProfile<
            Instruction = w65c816::Instruction,
            AnalysisPoint = AnalysisPoint,
            Location = Location,
            CodeLocation = CodeLocation,
        >,
{
    use w65c816::{AccumulatorView::Full, Location::Register, RegisterLocation::*};
    let pc = |i| CodeLocation::new(0x80, i);
    let decode = |i, bytes: &[u8]| {
        (
            pc(i),
            w65c816::decode_bytes(bytes, mode.widths())
                .unwrap()
                .instruction,
        )
    };
    let cmp = [0xc9, p]; // CMP #p in M8, or NOP for unconstrained flags
    let prefix = if p == 3 { &[0xea][..] } else { &cmp };
    let b = prefix.len() as u16;
    let code = [
        decode(0, prefix),
        decode(b, &[0xf0, 9]), // BEQ exit
        decode(b + 2, &[op, 0x34, 0x12]),
        decode(b + 5, &[0x99, 0, 0]), // STA $0000,Y
        decode(b + 8, &[0xb0, 1]),    // BCS exit
        decode(b + 10, &[0xea]),
    ];
    let width = mode.widths().index;
    let regs = [Accumulator(Full), X(width), Y(width), DataBank].map(Register);
    let inputs = regs
        .iter()
        .cloned()
        .zip([c, ring - 1, 0, 0])
        .collect::<Vec<_>>();
    let base = RegisterAnalysis::<S>::analyze_with_inputs(
        &code,
        AnalysisPoint::new(pc(0), mode),
        &regs,
        &inputs,
    )
    .unwrap();
    let advance = |start: u32, n| {
        (if op == 0x54 {
            start + n
        } else {
            start.wrapping_sub(n)
        }) & (ring - 1)
    };
    observe(
        base,
        &regs,
        Probes {
            destination: 0x340000,
            continuation: 0x340000 + advance(0, c + 1),
            last_read: 0x120000 + advance(ring - 1, c),
            other_write: 0x340000 + advance(0, c),
        },
    )
}

pub(super) fn compare(rows: &mut Rows) {
    for op in [0xedb0, 0xedb8, 0xedb1, 0xedb9] {
        for bc in [1, 2, 4] {
            for p in 0..4 {
                rows.check(
                    "guardedRepeatZ",
                    &[op.into(), bc.into(), p.into()],
                    zilog(op, bc, p),
                );
            }
        }
    }
    for op in [0x54, 0x44] {
        for ring in [256, 65536] {
            for c in [1, 257] {
                for p in 0..4 {
                    let actual = if ring == 256 {
                        wdc::<W65C816M8X8>(CpuMode::NATIVE_M8_X8, op, ring, c, p)
                    } else {
                        wdc::<W65C816M8X16>(CpuMode::NATIVE_M8_X16, op, ring, c, p)
                    };
                    rows.check("guardedRepeatW", &[op.into(), ring, c, p.into()], actual);
                }
            }
        }
    }
}
