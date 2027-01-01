//! Certificates are proposed directly from verification/graph-certificates.md.
//! A separate comparison exercises the exporting analysis.
#![cfg(any(feature = "z80-core", feature = "w65c816"))]
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{
        CertificateError as Bad, Policy,
        block::{RepeatCertificate, RepeatState},
    },
};
fn span(first: u32, len: u32) -> ByteSpan {
    ByteSpan::new(first, len).unwrap()
}
fn known(values: &[u32]) -> RepeatState {
    RepeatState {
        values: values.iter().copied().map(Some).collect(),
    }
}

#[cfg(feature = "z80-core")]
mod z {
    use super::*;
    use program_analysis::memory::Violation;
    use z80::{
        ByteOperand,
        ByteRegister::*,
        Instruction as I,
        Location::{self, ByteRegister as R},
        Z80,
    };
    const REGS: [Location; 6] = [R(H), R(L), R(B), R(C), R(D), R(E)];
    fn start(op: I, next: I, values: &[u32; 6]) -> RegisterAnalysis<Z80> {
        let inputs = REGS.into_iter().zip(*values).collect::<Vec<_>>();
        RegisterAnalysis::analyze_with_inputs(&[(2, next), (0, op)], 0, &REGS, &inputs).unwrap()
    }
    #[test]
    fn a_copy_cannot_omit_an_access_or_the_one_past_store() {
        let entry = [0x12, 0xff, 0, 2, 0x80, 0xff];
        let base = start(I::Ldir, I::LdDEA, &entry);
        let mut cert = RepeatCertificate {
            states: vec![vec![known(&entry)], vec![known(&[0x13, 1, 0, 0, 0x81, 1])]],
        };
        let good = Policy {
            readable: &[span(0x12ff, 2)],
            writable: &[span(0x80ff, 3)],
            protected: &[],
        };
        cert.check(&base, &good).unwrap();
        for (read, write, index, op) in [(1, 3, 1, 2), (2, 1, 1, 3), (2, 2, 0, 0)] {
            let p = Policy {
                readable: &[span(0x12ff, read)],
                writable: &[span(0x80ff, write)],
                protected: &[],
            };
            assert!(
                matches!(cert.check(&base,&p), Err(Bad::Obligation(Violation::Operand{input,operand,..})) if input==index && operand==op)
            );
        }
        let emitted = base.with_repeats().unwrap();
        assert_eq!(emitted.certificate(), cert);
        cert.states[1].clear();
        assert_eq!(
            cert.check(emitted.ordinary(), &good),
            Err(Bad::MissingSuccessor {
                input: 1,
                successor: 0
            })
        );
    }
    #[test]
    fn search_stops_preserve_the_particular_register_pairs() {
        let entry = [0x12, 0xfe, 0, 3, 4, 5];
        let base = start(
            I::Cpir,
            I::LdRR(ByteOperand::IndirectHl, ByteOperand::A),
            &entry,
        );
        let exits = vec![
            known(&[0x12, 0xff, 0, 2, 4, 5]),
            known(&[0x13, 0, 0, 1, 4, 5]),
            known(&[0x13, 1, 0, 0, 4, 5]),
        ];
        let cert = RepeatCertificate {
            states: vec![vec![known(&entry)], exits],
        };
        let p = Policy {
            readable: &[span(0x12fe, 3)],
            writable: &[span(0x12ff, 3)],
            protected: &[],
        };
        cert.check(&base, &p).unwrap();
        for stop in 0..3 {
            let mut missing = cert.clone();
            missing.states[1].remove(stop);
            assert!(matches!(
                missing.check(&base, &p),
                Err(Bad::MissingSuccessor { .. })
            ));
        }
        let mut crossed = cert.clone();
        crossed.states[1][0].values[1] = Some(0);
        crossed.states[1][1].values[1] = Some(255);
        assert!(matches!(
            crossed.check(&base, &p),
            Err(Bad::MissingSuccessor { .. })
        ));
        let mut wider = cert.clone();
        for arrival in &mut wider.states[1] {
            arrival.values[3] = None;
        }
        wider.check(&base, &p).unwrap();
        wider.states[1][0].values[0] = None;
        assert!(matches!(wider.check(&base, &p), Err(Bad::Obligation(_))));
    }
    #[test]
    fn widened_search_never_authorizes_a_sample_or_a_shorter_read() {
        let entry = [0, 0, 1, 1, 4, 5];
        let graph = start(I::Cpir, I::Nop, &entry).with_repeats().unwrap();
        let mut cert = graph.certificate();
        let p = Policy {
            readable: &[span(0, 257)],
            ..Policy::default()
        };
        cert.check(graph.ordinary(), &p).unwrap();
        assert!(matches!(
            cert.check(
                graph.ordinary(),
                &Policy {
                    readable: &[span(0, 256)],
                    ..p
                }
            ),
            Err(Bad::Obligation(Violation::Operand {
                input: 1,
                operand: 256,
                ..
            }))
        ));
        cert.states[1][0].values[2] = Some(0);
        assert!(matches!(
            cert.check(graph.ordinary(), &p),
            Err(Bad::MissingSuccessor { .. })
        ));
    }
    #[test]
    fn only_a_repeat_may_discharge_its_own_backedge() {
        let b = R(B);
        let code = [(0, I::Djnz(-2)), (2, I::Nop)];
        let base = RegisterAnalysis::<Z80>::analyze_with_inputs(&code, 0, &[b], &[(b, 2)]).unwrap();
        let cert = RepeatCertificate {
            states: vec![vec![known(&[2])], vec![known(&[1])]],
        };
        assert_eq!(
            cert.check(&base, &Policy::default()),
            Err(Bad::MissingSuccessor {
                input: 0,
                successor: 0
            })
        );
    }

    #[test]
    fn an_ordinary_loop_checks_initial_state_and_backedge_separately() {
        let b = R(B);
        let code = [(0, I::LdRImm(ByteOperand::B, 1)), (2, I::Jp(0))];
        let base = RegisterAnalysis::<Z80>::analyze_with_inputs(&code, 0, &[b], &[(b, 0)]).unwrap();
        let mut cert = RepeatCertificate {
            states: vec![vec![known(&[0]), known(&[1])], vec![known(&[1])]],
        };
        let p = Policy::default();
        cert.check(&base, &p).unwrap();
        let unknown = RegisterAnalysis::<Z80>::analyze(&code, 0, &[b]).unwrap();
        assert_eq!(cert.check(&unknown, &p), Err(Bad::MissingEntry));
        cert.states[0] = vec![known(&[0])];
        assert_eq!(
            cert.check(&base, &p),
            Err(Bad::MissingSuccessor {
                input: 1,
                successor: 0
            })
        );
        cert.states[0] = vec![RepeatState { values: vec![None] }];
        cert.check(&unknown, &p).unwrap();
        cert.states[0][0].values.clear();
        assert!(matches!(
            cert.check(&base, &p),
            Err(Bad::InvalidState { .. })
        ));
        cert.states.pop();
        assert!(matches!(cert.check(&base, &p), Err(Bad::PointCount { .. })));
    }
}

#[cfg(feature = "w65c816")]
#[test]
fn mvn_resume_uses_the_full_accumulator_and_the_destination_bank() {
    use w65c816::{
        AccumulatorView::Full, AnalysisPoint, CodeLocation, CpuMode, Location::Register,
        RegisterLocation::*, W65C816M8X8, Width::Eight, decode_bytes,
    };
    let mode = CpuMode::NATIVE_M8_X8;
    let pc = |x| CodeLocation::new(0x80, x);
    let op = |bytes: &[u8]| decode_bytes(bytes, mode.widths()).unwrap().instruction;
    let regs = [Accumulator(Full), X(Eight), Y(Eight), DataBank].map(Register);
    let values = [1, 255, 255, 0];
    let inputs = regs.clone().into_iter().zip(values).collect::<Vec<_>>();
    let base = RegisterAnalysis::<W65C816M8X8>::analyze_with_inputs(
        &[(pc(0), op(&[0x54, 0x34, 0x12])), (pc(3), op(&[0x99, 0, 0]))],
        AnalysisPoint::new(pc(0), mode),
        &regs,
        &inputs,
    )
    .unwrap();
    let mut cert = RepeatCertificate {
        states: vec![vec![known(&values)], vec![known(&[65535, 1, 1, 0x34])]],
    };
    let p = Policy {
        readable: &[span(0x120000, 1), span(0x1200ff, 1)],
        writable: &[span(0x340000, 2), span(0x3400ff, 1)],
        protected: &[],
    };
    cert.check(&base, &p).unwrap();
    cert.states[1][0].values[3] = Some(0x12);
    assert!(matches!(
        cert.check(&base, &p),
        Err(Bad::MissingSuccessor { .. })
    ));
}
