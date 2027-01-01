//! Untrusted invariant proposals based on verification/guard-certificates.md.
#![cfg(any(
    feature = "arm7tdmi",
    feature = "sh2-core",
    feature = "z80-core",
    feature = "m68000-core",
    feature = "sm83-core"
))]
use program_analysis::{
    RegisterAnalysis,
    guarded::{GuardedCertificate, GuardedState},
    memory::{CertificateError as Bad, Policy},
};
fn state(flags: u8, values: Vec<Option<Vec<u32>>>) -> GuardedState {
    GuardedState {
        flags,
        pending: None,
        values,
    }
}
#[cfg(any(feature = "arm7tdmi", feature = "z80-core", feature = "m68000-core"))]
fn all(values: &[u32]) -> Vec<GuardedState> {
    (0..16)
        .map(|flags| state(flags, vec![Some(values.to_vec())]))
        .collect()
}

#[cfg(feature = "z80-core")]
mod zilog {
    use super::*;
    use z80::{ByteRegister::B, Instruction as I, Location::ByteRegister as R, Z80};
    #[test]
    fn a_loop_needs_every_start_and_the_updated_value_on_each_edge() {
        let b = R(B);
        let base = RegisterAnalysis::<Z80>::analyze_with_inputs(
            &[(2, I::Nop), (0, I::Djnz(-2))],
            0,
            &[b],
            &[(b, 2)],
        )
        .unwrap();
        let cert = GuardedCertificate {
            states: vec![all(&[1, 2]), all(&[0])],
        };
        let p = Policy::default();
        cert.check(&base, &p).unwrap();
        assert_eq!(base.guarded().certificate(), cert);
        let mut claim = cert.clone();
        claim.states[0].pop();
        assert_eq!(claim.check(&base, &p), Err(Bad::MissingEntry));
        let mut claim = cert.clone();
        claim.states[0][0].values[0] = Some(vec![1]);
        assert_eq!(claim.check(&base, &p), Err(Bad::MissingEntry));
        claim.states[0][0].values[0] = Some(vec![2]);
        assert_eq!(
            claim.check(&base, &p),
            Err(Bad::MissingSuccessor {
                input: 1,
                successor: 1
            })
        );
        let mut claim = cert;
        claim.states[1][0].values[0] = Some(vec![1]);
        assert_eq!(
            claim.check(&base, &p),
            Err(Bad::MissingSuccessor {
                input: 1,
                successor: 0
            })
        );
        claim.states[1][0].values[0] = None;
        claim.check(&base, &p).unwrap();
    }
    // With just 1 and 2, removing the revisit leaves one source.
    // The two remaining alternatives here require *different* edges.
    #[test]
    fn a_three_visit_loop_cannot_lose_the_middle_visit() {
        let b = R(B);
        let base = RegisterAnalysis::<Z80>::analyze_with_inputs(
            &[(0, I::Djnz(-2)), (2, I::Nop)],
            0,
            &[b],
            &[(b, 3)],
        )
        .unwrap();
        let mut claim = GuardedCertificate {
            states: vec![all(&[1, 2, 3]), all(&[0])],
        };
        let p = Policy::default();
        claim.check(&base, &p).unwrap();
        claim.states[0][0].values[0] = Some(vec![1, 3]);
        assert_eq!(
            claim.check(&base, &p),
            Err(Bad::MissingSuccessor {
                input: 0,
                successor: 0
            })
        );
    }

    #[test]
    fn a_malformed_claim_never_enters_the_cpu_rules() {
        let b = R(B);
        let base = RegisterAnalysis::<Z80>::analyze(&[(0, I::Nop)], 0, &[b]).unwrap();
        let mut bad = base.guarded().certificate();
        bad.states[0][0].values[0] = Some(vec![0]);
        assert_eq!(bad.check(&base, &Policy::default()), Err(Bad::MissingEntry));
        let mut pending = state(0, vec![None]);
        pending.pending = Some(false);
        for corrupt in [
            pending,
            state(16, vec![None]),
            state(255, vec![None]),
            state(1, vec![None]),
            state(0, vec![]),
            state(0, vec![Some(vec![])]),
            state(0, vec![Some(vec![4, 3])]),
            state(0, vec![Some(vec![4, 4])]),
            state(0, vec![Some((0..257).collect())]),
        ] {
            bad.states[0][0] = corrupt;
            assert!(matches!(
                bad.check(&base, &Policy::default()),
                Err(Bad::InvalidState { input: 0, .. })
            ));
        }
        bad.states.clear();
        assert!(matches!(
            bad.check(&base, &Policy::default()),
            Err(Bad::PointCount { .. })
        ));
    }
}

#[cfg(feature = "sh2-core")]
mod superh {
    use super::*;
    use sh2::{Instruction::*, Location, Register, Sh2, SrField};
    #[test]
    fn sample_before_the_slot_and_forward_after_it() {
        let t = Location::SrField(SrField::T);
        let code = [
            (10, Nop),
            (6, Nop),
            (4, ClrT),
            (0, SetT),
            (2, Bts { disp: 2 }),
        ];
        let base = RegisterAnalysis::<Sh2>::analyze(&code, 0, &[t]).unwrap();
        let mut cert: GuardedCertificate = base.guarded().certificate();
        let i = |id| {
            (0..5)
                .find(|&i| base.graph().input_index(i) == Some(id))
                .unwrap()
        };
        let p = Policy::default();
        cert.check(&base, &p).unwrap();
        assert_eq!(cert.states[i(2)][0].pending, Some(true));
        assert_eq!(cert.states[i(0)], [state(0, vec![Some(vec![0])])]);
        assert!(cert.states[i(1)].is_empty());
        cert.states[i(2)][0].pending = Some(false);
        assert_eq!(
            cert.check(&base, &p),
            Err(Bad::MissingSuccessor {
                input: 4,
                successor: 2
            })
        );
        cert.states[i(2)][0].pending = Some(true);
        cert.states[i(0)].clear();
        assert_eq!(
            cert.check(&base, &p),
            Err(Bad::MissingSuccessor {
                input: 2,
                successor: 0
            })
        );
    }
    #[test]
    fn the_immutable_literal_is_part_of_the_checked_input() {
        let r = Register::R1;
        let reg = Location::Register(r);
        let code = [
            (0, MovLPcRel { rn: r, disp: 3 }),
            (2, CmpPl { rn: r }),
            (4, Bt { disp: 1 }),
            (6, Nop),
            (10, Nop),
        ];
        let with = |v: u32| {
            RegisterAnalysis::<Sh2>::analyze_with_literals(
                &code,
                0,
                &[reg],
                &[(16, v.to_be_bytes())],
            )
            .unwrap()
        };
        let base = with(u32::MAX);
        let p = Policy {
            readable: &[program_analysis::ByteSpan::new(16, 4).unwrap()],
            ..Policy::default()
        };
        let cert = base.guarded().certificate();
        cert.check(&base, &p).unwrap();
        assert!(matches!(
            cert.check(&with(1), &p),
            Err(Bad::MissingSuccessor { input: 0, .. })
        ));
        let unknown = RegisterAnalysis::<Sh2>::analyze(&code, 0, &[reg]).unwrap();
        assert!(matches!(
            cert.check(&unknown, &p),
            Err(Bad::MissingSuccessor { input: 0, .. })
        ));
    }
}

#[cfg(feature = "arm7tdmi")]
mod arm {
    use super::*;
    use arm7tdmi::{AnalysisPoint, Arm7TdmiArm, Location, ProcessorMode, Register};
    use program_analysis::{ByteSpan, memory::Violation};
    const IRQ: AnalysisPoint = AnalysisPoint::arm(0x0300_0000, ProcessorMode::Irq);
    fn r(n: u8) -> Location {
        Location::Register(IRQ.register_location(Register::new(n).unwrap()))
    }
    fn run(
        words: &[u32],
        regs: &[Location],
        inputs: &[(Location, u32)],
    ) -> RegisterAnalysis<Arm7TdmiArm> {
        let code = words
            .iter()
            .enumerate()
            .map(|(i, w)| {
                (
                    0x0300_0000 + 4 * i as u32,
                    arm7tdmi::decode_arm_bytes(&w.to_le_bytes()).unwrap(),
                )
            })
            .collect::<Vec<_>>();
        RegisterAnalysis::analyze_with_inputs(&code, IRQ, regs, inputs).unwrap()
    }
    #[test]
    fn an_executing_store_cannot_omit_its_last_byte() {
        let program = [0xe3500000, 0x15810004, 0xe12fff1e];
        let analyze = |n| run(&program, &[r(0), r(1)], &[(r(0), n), (r(1), 0x02000000)]);
        let yes = analyze(1);
        let no = analyze(0);
        let p = Policy {
            writable: &[ByteSpan::new(0x02000004, 4).unwrap()],
            ..Policy::default()
        };
        let denied = Policy {
            protected: &[ByteSpan::new(0x02000007, 1).unwrap()],
            ..p
        };
        let cert = yes.guarded().certificate();
        cert.check(&yes, &p).unwrap();
        assert!(matches!(
            cert.check(&yes, &denied),
            Err(Bad::Obligation(Violation::Operand { input: 1, .. }))
        ));
        let mut skip = no.guarded().certificate();
        skip.check(&no, &Policy::default()).unwrap();
        assert_eq!(skip.check(&yes, &p), Err(Bad::MissingEntry));
        skip.states[2].clear();
        assert_eq!(
            skip.check(&no, &p),
            Err(Bad::MissingSuccessor {
                input: 1,
                successor: 2
            })
        );
    }

    #[test]
    fn masks_cover_holes_and_reject_a_missing_submask() {
        let base = run(&[0xe2010005, 0xe12fff1e], &[r(0)], &[]);
        let initial = (0..16).map(|f| state(f, vec![None])).collect();
        let mut cert = GuardedCertificate {
            states: vec![initial, all(&[0, 1, 4, 5])],
        };
        cert.check(&base, &Policy::default()).unwrap();
        cert.states[1][4].values[0] = Some(vec![0, 1, 5]);
        assert!(matches!(
            cert.check(&base, &Policy::default()),
            Err(Bad::MissingSuccessor {
                input: 0,
                successor: 1
            })
        ));
    }
}

#[cfg(feature = "m68000-core")]
#[test]
fn dbf_preserves_the_upper_word_on_every_visit() {
    use m68000::{AnalysisPoint, CodeLocation, DataRegister, Location, Mc68000, PrivilegeMode};
    let d = Location::DataRegister {
        register: DataRegister::D0,
        byte_len: 4,
    };
    let pc = CodeLocation::new(0);
    let code = m68000::verify_placed_program(&[0x51, 0xc8, 0xff, 0xfe, 0x4e, 0x71], pc)
        .unwrap()
        .into_iter()
        .map(|p| (p.location, p.instruction))
        .collect::<Vec<_>>();
    let base = RegisterAnalysis::<Mc68000>::analyze_with_inputs(
        &code,
        AnalysisPoint::new(pc, PrivilegeMode::Supervisor),
        &[d],
        &[(d, 0x12340001)],
    )
    .unwrap();
    let mut cert = GuardedCertificate {
        states: vec![all(&[0x12340000, 0x12340001]), all(&[0x1234ffff])],
    };
    cert.check(&base, &Policy::default()).unwrap();
    cert.states[1][14].values[0] = Some(vec![0xffff]);
    assert!(matches!(
        cert.check(&base, &Policy::default()),
        Err(Bad::MissingSuccessor {
            input: 0,
            successor: 1
        })
    ));
}

#[cfg(feature = "sm83-core")]
#[test]
fn when_both_arms_share_a_destination_it_is_required_for_every_assignment() {
    use sm83::{Condition, Instruction::*, Sm83};
    let base = RegisterAnalysis::<Sm83>::analyze(
        &[(0, JumpRelativeIf(Condition::C, 0)), (2, Nop)],
        0,
        &[],
    )
    .unwrap();
    let rows = [0, 2, 4, 6]
        .into_iter()
        .map(|f| state(f, vec![]))
        .collect::<Vec<_>>();
    let mut cert = GuardedCertificate {
        states: vec![rows.clone(), rows],
    };
    cert.check(&base, &Policy::default()).unwrap();
    cert.states[1].pop();
    assert_eq!(
        cert.check(&base, &Policy::default()),
        Err(Bad::MissingSuccessor {
            input: 0,
            successor: 1
        })
    );
}
