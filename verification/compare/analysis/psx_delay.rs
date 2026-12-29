//! IDT R30xx load delay. Compare visible values, pending reads and
//! readiness separately, including two loads arriving from distinct slots.
use super::Rows;
use program_analysis::{
    AnalysisError, ByteSpan, PendingRead, ReadyError, RegisterAnalysis,
    alignment::Error,
    guarded::{GuardedAnalysis, ScratchError},
    memory::{CertificateError, Policy, Reason, Violation},
    verify_ready_paths,
};
use psx_r3000a::{
    Instruction, Location, Location::Gpr, PsxR3000A as Cpu, Register as R, decode_word,
};
use typed_isa_core::{AccessKind, AccessOccurrence, PathAction, PathError};

const T0: Location = Gpr(R::T0);
const A1: Location = Gpr(R::A1);
const DATA: u32 = 0x100;
type Code = Vec<(u32, Instruction)>;
type Analysis = RegisterAnalysis<Cpu>;

fn routine(words: &[u32]) -> Code {
    // Each path exits via JR ra and a mandatory NOP slot.
    words
        .iter()
        .copied()
        .chain([0x03e0_0008, 0])
        .enumerate()
        .map(|(i, w)| {
            let pc = 4 * i as u32;
            (pc, decode_word(w, pc).unwrap())
        })
        .collect()
}

fn index(base: &Analysis, input: usize) -> usize {
    let graph = base.graph();
    (0..graph.facts().instructions().len())
        .find(|&i| graph.input_index(i) == Some(input))
        .unwrap()
}

// Require the exact source and destination, including on the two slot
// edges. An unrelated hazard must not turn into a passing negative case.
fn early<const N: usize>(base: &Analysis, edges: [(usize, usize); N]) -> [u32; N] {
    let reads = base.pending_reads();
    let flags = edges.map(|(producer, input)| {
        u32::from(reads.contains(&PendingRead {
            producer,
            input,
            location: T0,
        }))
    });
    assert_eq!(flags.iter().sum::<u32>(), reads.len() as u32);
    flags
}

fn ready(code: &Code, consumers: &[usize], join: Option<usize>) -> u32 {
    let result = verify_ready_paths::<Cpu, _, ()>(code, 0, (), |step, _| {
        Ok(if step.successors.is_empty() {
            PathAction::Exit
        } else {
            PathAction::Continue
        })
    });
    match result {
        Ok(()) => 1,
        Err(PathError::Rejected(i, ReadyError::PendingAccess(l)))
            if l == T0 && consumers.contains(&i) =>
        {
            0
        }
        Err(PathError::Conflict(i)) if Some(i) == join => 0,
        Err(e) => panic!("unexpected readiness error {e:?}"),
    }
}

fn value(numbers: Option<Vec<u32>>) -> u32 {
    match numbers.as_deref() {
        None => 0,
        Some([v]) => v + 1,
        other => panic!("expected a singleton or unknown, got {other:?}"),
    }
}

fn store(base: u32) -> u32 {
    0xac0a_0000 | (base << 21) // SW t2,0(base)
}

fn start(g: &GuardedAnalysis<'_, Cpu>, i: usize) -> u32 {
    let cases = g.memory_cases(i).unwrap();
    let [case] = cases.as_slice() else {
        panic!("expected one executing SW")
    };
    let [op] = case.as_slice() else {
        panic!("expected one operand")
    };
    assert_eq!(op.source.kind, AccessKind::Write);
    assert_eq!(op.source.occurrence, AccessOccurrence::Always);
    match op.bytes {
        Ok(bytes) => {
            assert_eq!(bytes.last() - bytes.first(), 3);
            bytes.first() + 1
        }
        Err(Error::Unresolved) => 0,
        Err(e) => panic!("unexpected SW address error {e:?}"),
    }
}

fn scratch(base: &Analysis, load: u32, branch: usize, gap: u32) {
    let site = index(base, branch);
    let fragment = [decode_word(0x3408_0001, 4 * branch as u32).unwrap()];
    let check =
        |outputs: &[Location]| base.verify_scratch_before(site, &fragment, outputs, |_, _| true);
    if gap == 0 {
        // Even a permitted output cannot advance a delayed write.
        assert_eq!(
            check(&[T0]),
            Err(ScratchError::Pending {
                site,
                producer: index(base, 1),
                location: if load == 8 { T0 } else { Gpr(R::T1) },
            })
        );
    } else {
        assert_eq!(check(&[]), Err(ScratchError::Live(0, T0)));
        check(&[T0]).unwrap();
    }
}

fn delay(old: u32, load: u32, gap: u32, ne: u32, reg: u32) -> [u32; 11] {
    // ORI t0,zero,old; LW load,0(a1); optional NOP; BEQ/BNE t0,zero,+2.
    let mut words = vec![0x3408_0000 | old, 0x8ca0_0000 | (load << 16)];
    if gap == 1 {
        words.push(0);
    }
    let owner = words.len();
    words.extend([0x1100_0002 | (ne << 26), store(reg), 0, 0]);
    let code = routine(&words);
    let base = Analysis::analyze_with_inputs(&code, 0, &[T0, A1], &[(A1, DATA)]).unwrap();
    let branch = index(&base, owner);
    let slot = index(&base, owner + 1);
    assert_eq!(base.graph().slot_owner(slot), Some(branch));
    let [pending] = early(&base, [(1, owner)]);
    scratch(&base, load, owner, gap);
    let g = base.guarded();
    let policy = Policy {
        readable: &[ByteSpan::new(DATA, 4).unwrap()],
        writable: &[
            ByteSpan::new(old, 4).unwrap(),
            ByteSpan::new(DATA, 4).unwrap(),
        ],
        protected: &[],
    };
    let allowed = g.verify_memory(&policy);
    if let Err(e) = allowed {
        assert_eq!(
            e,
            Violation::Operand {
                input: owner + 1,
                operand: 0,
                kind: AccessKind::Write,
                reason: Reason::Address(Error::Unresolved),
            }
        );
    }
    let mut cert = g.certificate();
    let certified = cert.check(&base, &policy);
    assert_eq!(certified, allowed.map_err(CertificateError::Obligation));
    cert.states[slot].clear();
    let lost = cert.check(&base, &policy);
    if let Err(e) = lost {
        assert_eq!(
            e,
            CertificateError::MissingSuccessor {
                input: owner,
                successor: owner + 1
            }
        );
    }
    [
        value(g.values_before(branch, &T0)),
        value(g.values_after(branch, &T0)),
        value(g.values_before(slot, &T0)),
        pending,
        ready(&code, &[owner], None),
        start(&g, slot),
        u32::from(allowed.is_ok()),
        g.branch_taken(branch)
            .map_or(0, |taken| 1 + u32::from(taken)),
        u32::from(g.reachable(index(&base, owner + 2))),
        u32::from(certified.is_ok()),
        u32::from(lost.is_ok()),
    ]
}

fn forward(first: u32, second: u32, alias: u32, gap: u32) -> [u32; 8] {
    // LW/LWL/LWR t0,0(a1); LWL/LWR t0,1(a1 or t0); optional NOP; SW.
    let first = [0x8ca8_0000, 0x88a8_0000, 0x98a8_0000][first as usize];
    let second = if second == 1 {
        0x8808_0001
    } else {
        0x9808_0001
    };
    let reg = if alias == 1 { 8 } else { 5 };
    let mut words = vec![first, second | (reg << 21)];
    if gap == 1 {
        words.push(0);
    }
    let sw = words.len();
    words.extend([store(8), 0]);
    let code = routine(&words);
    let ready = ready(&code, &[1, sw], None);
    match Analysis::analyze_with_inputs(&code, 0, &[T0, A1], &[(A1, DATA), (T0, 128)]) {
        Ok(base) => {
            let [merge, write] = early(&base, [(0, 1), (1, sw)]);
            let g = base.guarded();
            [
                1,
                merge,
                write,
                ready,
                value(g.values_after(index(&base, 0), &T0)),
                value(g.values_before(index(&base, 1), &T0)),
                value(g.values_after(index(&base, 1), &T0)),
                start(&g, index(&base, sw)),
            ]
        }
        Err(AnalysisError::PendingWrite(1)) => [0, 0, 0, ready, 0, 0, 0, 0],
        Err(e) => panic!("unexpected pair rejection {e}"),
    }
}

fn join(left: u32, right: u32, reg: u32) -> [u32; 10] {
    let load = |r: u32| {
        if r == 0 {
            0
        } else {
            0x8ca0_0000_u32 | (r << 16)
        }
    };
    // BEQ a0,zero,+3 chooses one of two J 28 instructions. Each slot
    // can supply a delayed value to the very same first store.
    let code = routine(&[
        0x3408_0080,
        0x1080_0003,
        0,
        0x0800_0007,
        load(left),
        0x0800_0007,
        load(right),
        store(reg),
        store(reg),
    ]);
    let base = Analysis::analyze_with_inputs(&code, 0, &[T0, A1], &[(A1, DATA)]).unwrap();
    let first = index(&base, 7);
    let next = index(&base, 8);
    let [l, r] = early(&base, [(4, 7), (6, 7)]);
    let g = base.guarded();
    let policy = Policy {
        readable: &[ByteSpan::new(DATA, 4).unwrap()],
        writable: &[
            ByteSpan::new(128, 4).unwrap(),
            ByteSpan::new(DATA, 4).unwrap(),
        ],
        protected: &[],
    };
    let mut cert = g.certificate();
    let certified = cert.check(&base, &policy);
    let direct = g.verify_memory(&policy);
    if let Err(ref failure) = direct {
        assert_eq!(
            *failure,
            Violation::Operand {
                input: 8,
                operand: 0,
                kind: AccessKind::Write,
                reason: Reason::Address(Error::Unresolved),
            }
        );
    }
    assert_eq!(certified, direct.map_err(CertificateError::Obligation));
    // Offer the old singleton at the second SW. With a1 as the base
    // the permission policy by itself could never detect the stale t0.
    assert!(!cert.states[next].is_empty());
    for arrival in &mut cert.states[next] {
        arrival.values[0] = Some(vec![128]);
    }
    let offered = cert.check(&base, &policy);
    if let Err(ref e) = offered {
        assert_eq!(
            *e,
            CertificateError::MissingSuccessor {
                input: 7,
                successor: 8
            }
        );
    }
    [
        value(g.values_before(first, &T0)),
        value(g.values_after(first, &T0)),
        l,
        r,
        ready(&code, &[7], Some(7)),
        start(&g, first),
        start(&g, next),
        direct.is_ok().into(),
        certified.is_ok().into(),
        offered.is_ok().into(),
    ]
}

pub(super) fn compare(rows: &mut Rows) {
    for old in [0, 128] {
        for load in [8, 9] {
            for gap in [0, 1] {
                for ne in [0, 1] {
                    for base in [8, 5] {
                        rows.check(
                            "psx-delay",
                            &[old, load, gap, ne, base],
                            delay(old, load, gap, ne, base),
                        );
                    }
                }
            }
        }
    }
    for first in 0..=2 {
        for second in [1, 2] {
            for alias in [0, 1] {
                for gap in [0, 1] {
                    rows.check(
                        "psx-forward",
                        &[first, second, alias, gap],
                        forward(first, second, alias, gap),
                    );
                }
            }
        }
    }
    for left in [0, 8, 9] {
        for right in [0, 8, 9] {
            for base in [8, 5] {
                rows.check("psx-join", &[left, right, base], join(left, right, base));
            }
        }
    }
}
