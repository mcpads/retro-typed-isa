//! Direct proposals independent of the worklist. Zilog UM008011-0816,
//! CPIR (pp. 139–140), jump, call and return groups.
#![cfg(feature = "z80-core")]
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{
        CertificateError as Bad, Policy, Reason, Violation,
        block::{GuardedRepeatCertificate as Cert, GuardedRepeatState as State},
    },
};
use z80::{
    ByteOperand::{A, IndirectHl},
    ByteRegister::{B, C, H, L},
    Condition::Nc,
    Flag::{Carry, ParityOverflow, Sign, Zero},
    Instruction as I,
    Location::{self, ByteRegister as R, Flag as F},
    Z80,
};

fn span(first: u32, len: u32) -> ByteSpan {
    ByteSpan::new(first, len).unwrap()
}

const LOCS: [Location; 8] = [
    R(B),
    R(C),
    R(H),
    R(L),
    F(Sign),
    F(Zero),
    F(Carry),
    F(ParityOverflow),
];

// Assignment bits are S, Z, C and P/V. Track all four explicitly too.
fn row(flags: u8, bc: u16, hl: u16) -> State {
    let [b, c] = bc.to_be_bytes();
    let [h, l] = hl.to_be_bytes();
    let values = [
        b,
        c,
        h,
        l,
        flags >> 3,
        (flags >> 2) & 1,
        (flags >> 1) & 1,
        flags & 1,
    ]
    .map(|n| Some(u32::from(n)))
    .to_vec();
    State { flags, values }
}

fn search(bc: u16, last: I) -> (RegisterAnalysis<Z80>, Cert) {
    // JR NC exits the graph. Only C=1 reaches CPIR and its continuation.
    let code = [(4, last), (2, I::Cpir), (0, I::JrCond(Nc, 4))];
    let inputs = [
        (R(B), u32::from(bc >> 8)),
        (R(C), u32::from(bc & 255)),
        (R(H), 0x12),
        (R(L), 0xfe),
    ];
    let base = RegisterAnalysis::<Z80>::analyze_with_inputs(&code, 0, &LOCS, &inputs).unwrap();
    let start: Vec<_> = (0..16).map(|flags| row(flags, bc, 0x12fe)).collect();
    let active = start.iter().filter(|s| s.flags & 2 != 0).cloned().collect();
    (
        base,
        Cert {
            states: vec![start, active, vec![]],
        },
    )
}

#[test]
fn every_stop_keeps_its_counter_pointer_and_flag_assignment_together() {
    let (base, mut cert) = search(3, I::LdRR(IndirectHl, A));
    // Early matches have P/V=1. Exhaustion admits a last match and
    // differences of either sign, all with P/V=0.
    cert.states[2] = vec![
        row(7, 2, 0x12ff),
        row(7, 1, 0x1300),
        row(6, 0, 0x1301),
        row(2, 0, 0x1301),
        row(10, 0, 0x1301),
    ];
    let p = Policy {
        readable: &[span(0x12fe, 3)],
        writable: &[span(0x12ff, 3)],
        protected: &[],
    };
    cert.check(&base, &p).unwrap();
    for i in 0..5 {
        let mut claim = cert.clone();
        claim.states[2].remove(i);
        assert_eq!(
            claim.check(&base, &p),
            Err(Bad::MissingSuccessor {
                input: 1,
                successor: 0
            })
        );
    }
    let mut crossed = cert.clone();
    crossed.states[2][0] = row(7, 1, 0x12ff);
    crossed.states[2][1] = row(7, 2, 0x1300);
    assert!(matches!(
        crossed.check(&base, &p),
        Err(Bad::MissingSuccessor { .. })
    ));
    let mut extra = cert.clone();
    extra.states[2].push(row(0, 3, 0x1302));
    assert!(matches!(
        extra.check(&base, &p),
        Err(Bad::Obligation(Violation::Operand {
            input: 0,
            reason: Reason::Outside { .. },
            ..
        }))
    ));
    *extra.states[2].last_mut().unwrap() = row(0, 3, 0x1300);
    extra.check(&base, &p).unwrap();
    for i in 4..8 {
        let mut claim = cert.clone();
        claim.states[2][0].values[i] = None;
        assert_eq!(
            claim.check(&base, &p),
            Err(Bad::InvalidState { input: 0, state: 0 })
        );
    }
    let mut wrong = cert.clone();
    wrong.states[2][0].values[6] = Some(0);
    assert_eq!(
        wrong.check(&base, &p),
        Err(Bad::InvalidState { input: 0, state: 0 })
    );
    for f in [16, 255] {
        let mut claim = cert.clone();
        claim.states[1][0].flags = f;
        assert_eq!(
            claim.check(&base, &p),
            Err(Bad::InvalidState { input: 1, state: 0 })
        );
    }
    cert.states[0].remove(0);
    assert_eq!(cert.check(&base, &p), Err(Bad::MissingEntry));
}

#[test]
fn widened_search_needs_every_assignment_and_the_last_read() {
    let (base, mut cert) = search(257, I::Nop);
    for flags in [2, 6, 7, 10] {
        let mut state = row(flags, 0, 0);
        state.values[..4].fill(None);
        cert.states[2].push(state);
    }
    let p = Policy {
        readable: &[span(0x12fe, 257)],
        ..Policy::default()
    };
    cert.check(&base, &p).unwrap();
    let short = Policy {
        readable: &[span(0x12fe, 256)],
        ..p
    };
    assert!(matches!(
        cert.check(&base, &short),
        Err(Bad::Obligation(Violation::Operand {
            input: 1,
            operand: 256,
            ..
        }))
    ));
    for i in 0..4 {
        let mut claim = cert.clone();
        claim.states[2][i].values[0] = Some(0);
        assert!(matches!(
            claim.check(&base, &p),
            Err(Bad::MissingSuccessor { .. })
        ));
    }
}

#[test]
fn ordinary_backedge_and_shared_destination_remain_obligations() {
    let code = [(0, I::Djnz(-2)), (2, I::JrCond(Nc, 0)), (4, I::Nop)];
    let b = R(B);
    let base = RegisterAnalysis::<Z80>::analyze_with_inputs(&code, 0, &[b], &[(b, 2)]).unwrap();
    let rows = |n| {
        (0..16)
            .map(|flags| State {
                flags,
                values: vec![Some(n)],
            })
            .collect::<Vec<_>>()
    };
    let mut header = rows(2);
    header.extend(rows(1));
    let cert = Cert {
        states: vec![header, rows(0), rows(0)],
    };
    let p = Policy::default();
    cert.check(&base, &p).unwrap();
    for (i, j, input, successor) in [(0, 16, 0, 0), (1, 0, 0, 1), (2, 0, 1, 2), (2, 2, 1, 2)] {
        let mut claim = cert.clone();
        claim.states[i].remove(j);
        assert_eq!(
            claim.check(&base, &p),
            Err(Bad::MissingSuccessor { input, successor })
        );
    }
}

#[test]
fn an_unknown_counter_needs_both_destinations() {
    let code = [(0, I::Djnz(2)), (2, I::Nop), (4, I::Nop)];
    let base = RegisterAnalysis::<Z80>::analyze(&code, 0, &[R(B)]).unwrap();
    let rows = (0..16)
        .map(|flags| State {
            flags,
            values: vec![None],
        })
        .collect::<Vec<_>>();
    let cert = Cert {
        states: vec![rows; 3],
    };
    let p = Policy::default();
    cert.check(&base, &p).unwrap();
    for successor in [1, 2] {
        let mut claim = cert.clone();
        claim.states[successor].remove(3);
        assert_eq!(
            claim.check(&base, &p),
            Err(Bad::MissingSuccessor {
                input: 0,
                successor
            })
        );
    }
    let mut sampled = cert;
    sampled.states[0][3].values[0] = Some(1);
    assert_eq!(sampled.check(&base, &p), Err(Bad::MissingEntry));
}

#[test]
fn a_skipped_call_or_return_needs_no_stack_permission_but_an_extra_state_does() {
    use z80::Location::StackPointer;
    for (op, sp) in [(I::CallCond(Nc, 0x1234), 0x4002), (I::RetCond(Nc), 0x4000)] {
        let base =
            RegisterAnalysis::<Z80>::analyze(&[(0, I::Scf), (1, op)], 0, &[StackPointer]).unwrap();
        let start: Vec<_> = (0..16)
            .map(|flags| State {
                flags,
                values: vec![None],
            })
            .collect();
        let skip = start.iter().filter(|s| s.flags & 2 != 0).cloned().collect();
        let mut cert = Cert {
            states: vec![start, skip],
        };
        let p = Policy::default();
        cert.check(&base, &p).unwrap();
        cert.states[1].push(State {
            flags: 0,
            values: vec![Some(sp)],
        });
        assert!(matches!(
            cert.check(&base, &p),
            Err(Bad::Obligation(Violation::Operand {
                input: 1,
                reason: Reason::Outside { .. },
                ..
            }))
        ));
        let stack = [span(0x4000, 2)];
        cert.check(
            &base,
            &Policy {
                readable: &stack,
                writable: &stack,
                ..p
            },
        )
        .unwrap();
        cert.states[1].last_mut().unwrap().values.clear();
        assert_eq!(
            cert.check(&base, &p),
            Err(Bad::InvalidState { input: 1, state: 8 })
        );
        cert.states.pop();
        assert_eq!(
            cert.check(&base, &p),
            Err(Bad::PointCount {
                expected: 2,
                actual: 1
            })
        );
    }
}
