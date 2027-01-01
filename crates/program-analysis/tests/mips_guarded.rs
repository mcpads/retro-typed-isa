//! Compare main memory permissions and the image checkers with explicit
//! instruction words. Each test states the visible value or edge in advance.
#![cfg(any(feature = "psx-r3000a-core", feature = "allegrex-core"))]
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{
        AllowedExit::External, CertificateError as Bad, ExitSite, Image, ImageContract, ImageEntry,
        Policy, Reason, Violation,
    },
};

fn span(at: u32, length: u32) -> ByteSpan {
    ByteSpan::new(at, length).unwrap()
}

fn site(input: usize) -> ExitSite {
    ExitSite {
        entry: 0,
        input,
        slot_owner: None,
    }
}

#[cfg(feature = "allegrex-core")]
#[test]
fn only_the_annulled_store_can_skip_the_final_protected_byte() {
    use allegrex::{
        Allegrex, AnalysisPoint, GeneralRegister as R, Location::GeneralRegister as G,
        VfpuPrefixState, decode_word,
    };
    use program_analysis::memory::{MappedError, StorageWindow};
    let point = |pc| AnalysisPoint::new(pc, VfpuPrefixState::inactive());
    let regs = [G(R::A0), G(R::A1)];
    let windows =
        [(0, 13, 0), (0x100, 3, 16), (0x103, 1, 1)].map(|(base, n, offset)| StorageWindow {
            logical: span(base, n),
            offset,
            space: 0,
        });
    let grant = Policy {
        writable: &[span(0x100, 4)],
        ..Policy::default()
    };
    let deny = Policy {
        protected: &[span(0x103, 1)],
        ..grant
    };
    for (branch, a0, store) in [
        (0x5080_0001, Some(0), true),  // BEQL taken
        (0x5080_0001, Some(1), false), // BEQL annulled
        (0x5080_0001, None, true),     // BEQL both possible
        (0x1080_0001, Some(0), true),  // BEQ taken
        (0x1080_0001, Some(1), true),  // BEQ not taken
        (0x1080_0001, None, true),     // BEQ both possible
        (0x5400_0001, Some(0), false), // BNEL zero,zero ignores a0
        (0x5400_0001, Some(1), false),
        (0x5400_0001, None, false), // BNEL zero,zero
    ] {
        // The two paths meet at the NOP at 8. SW t0,0(a1) lies at 4.
        let code = [(8, 0), (4, 0xaca8_0000), (0, branch)]
            .map(|(pc, w)| (pc, decode_word(w, pc).unwrap()));
        let mut inputs = vec![(G(R::A1), 0x100)];
        if let Some(n) = a0 {
            inputs.push((G(R::A0), n));
        }
        let entries = [ImageEntry {
            point: point(0),
            locations: &regs,
            inputs: &inputs,
        }];
        let contract = ImageContract {
            exits: &[(site(0), External(point(12)))],
            old_reads: &[],
        };
        let base =
            RegisterAnalysis::<Allegrex>::analyze_with_inputs(&code, point(0), &regs, &inputs)
                .unwrap();
        let graph = base.graph();
        let mut successors: Vec<_> = graph
            .successors(0)
            .unwrap()
            .iter()
            .map(|&i| graph.facts().instructions()[i].point.location)
            .collect();
        successors.sort_unstable();
        match branch {
            0x5080_0001 => assert_eq!(successors, [4, 8]),
            0x1080_0001 => assert_eq!(successors, [4]),
            0x5400_0001 => assert_eq!(successors, [8]),
            _ => unreachable!(),
        }
        let g = base.guarded();
        assert_eq!(
            g.branch_taken(0),
            if branch == 0x5400_0001 {
                Some(false)
            } else {
                a0.map(|n| n == 0)
            }
        );
        assert_eq!(base.verify_memory(&deny).is_ok(), branch == 0x5400_0001);
        let cert = g.certificate();
        cert.check(&base, &grant).unwrap();
        let direct = g.verify_memory(&deny);
        assert_eq!(direct.is_ok(), !store);
        if store {
            assert!(matches!(
                direct,
                Err(Violation::Operand {
                    input: 1,
                    reason: Reason::Protected { .. },
                    ..
                })
            ));
        }
        assert_eq!(cert.check(&base, &deny), direct.map_err(Bad::Obligation));
        let image = Image::<Allegrex>::new(&code).prepare().unwrap();
        let mapped = image.map_storage(&windows, &grant).unwrap();
        let check = mapped.check_certificate(&entries[0], &cert);
        if store {
            assert!(matches!(
                check,
                Err(Bad::Obligation(MappedError::Alias {
                    input: 1,
                    address: 0x103,
                    alias: 1,
                    ..
                }))
            ));
        } else {
            check.unwrap();
        }
        let checked = mapped.verify_guarded_complete(&entries, &contract);
        let certified = mapped.check_certified_complete(&entries, &[cert], &contract);
        if branch == 0x5400_0001 {
            use program_analysis::memory::{
                CertificateBatchError::Complete, CompletionError::Unreached,
            };
            // A statically absent slot still needs inventory coverage.
            assert!(matches!(checked, Err(Unreached(1))));
            assert!(matches!(certified, Err(Complete(Unreached(1)))));
        } else {
            assert_eq!(checked.is_ok(), !store);
            assert_eq!(certified.is_ok(), !store);
        }
    }
}

#[cfg(feature = "psx-r3000a-core")]
mod psx {
    use super::*;
    use program_analysis::{PendingRead, alignment::Error, memory::CompletionError};
    use psx_r3000a::{
        Instruction,
        Location::{self, Gpr},
        PsxR3000A as Cpu, Register as R, decode_word,
    };
    const T0: Location = Gpr(R::T0);
    const A0: Location = Gpr(R::A0);
    const A1: Location = Gpr(R::A1);
    const A2: Location = Gpr(R::A2);

    fn code<const N: usize>(words: [u32; N]) -> [(u32, Instruction); N] {
        std::array::from_fn(|i| {
            let pc = 4 * i as u32;
            (pc, decode_word(words[i], pc).unwrap())
        })
    }

    #[test]
    fn load_in_a_slot_expires_only_on_the_edge_that_reaches_the_join() {
        // Unknown a0 can go directly to the stores. The second branch
        // also reaches them iff a1 == 0. Both execute mandatory slots.
        let words = code([
            0x1080_0006,
            0, // BEQ a0,zero,28
            0x10a0_0004,
            0x8cc8_0000, // BEQ a1,zero,28 / LW t0,0(a2)
            0x0200_0008,
            0,
            0, // JR s0 / NOP, gap
            0xad00_0000,
            0xad00_0000, // SW zero,0(t0) twice
        ]);
        let policy = Policy {
            readable: &[span(0x200, 4)],
            writable: &[span(0x100, 4)],
            protected: &[],
        };
        for a1 in [Some(0), Some(1), None] {
            let mut inputs = vec![(T0, 0x100), (A2, 0x200)];
            if let Some(n) = a1 {
                inputs.push((A1, n));
            }
            let base =
                RegisterAnalysis::<Cpu>::analyze_with_inputs(&words, 0, &[T0, A0, A1, A2], &inputs)
                    .unwrap();
            let at = |input| {
                (0..words.len())
                    .find(|&i| base.graph().input_index(i) == Some(input))
                    .unwrap()
            };
            assert_eq!(
                base.pending_reads(),
                [PendingRead {
                    producer: 3,
                    input: 7,
                    location: T0
                }]
            );
            let g = base.guarded();
            assert_eq!(g.values_before(at(7), &T0), Some(vec![0x100]));
            let known = a1 == Some(1);
            assert_eq!(g.values_before(at(8), &T0), known.then_some(vec![0x100]));
            let allowed = g.verify_memory(&policy);
            assert_eq!(allowed.is_ok(), known);
            if !known {
                assert!(matches!(
                    allowed,
                    Err(Violation::Operand {
                        input: 8,
                        reason: Reason::Address(Error::Unresolved),
                        ..
                    })
                ));
            }
            let mut cert = g.certificate();
            assert_eq!(cert.check(&base, &policy), allowed.map_err(Bad::Obligation));
            cert.states[at(8)][0].values[0] = Some(vec![0x100]);
            if !known {
                assert_eq!(
                    cert.check(&base, &policy),
                    Err(Bad::MissingSuccessor {
                        input: 7,
                        successor: 8
                    })
                );
            }
        }
    }

    #[test]
    fn a_forwarded_merge_needs_the_partial_value_and_never_the_pre_pair_constant() {
        for [first, second] in [[0x88a8_0003, 0x98a8_0000], [0x98a8_0000, 0x88a8_0003]] {
            let words = code([first, second, 0]);
            let base = RegisterAnalysis::<Cpu>::analyze_with_inputs(
                &words,
                0,
                &[T0, A1],
                &[(T0, 0x100), (A1, 0x201)],
            )
            .unwrap();
            let g = base.guarded();
            assert_eq!(g.values_after(0, &T0), Some(vec![0x100]));
            assert_eq!(g.values_before(1, &T0), None);
            assert_eq!(g.values_before(2, &T0), None);
            let policy = Policy {
                readable: &[span(0x200, 8)],
                ..Policy::default()
            };
            let mut cert = g.certificate();
            cert.check(&base, &policy).unwrap();
            cert.states[1][0].values[0] = Some(vec![0x100]);
            assert_eq!(
                cert.check(&base, &policy),
                Err(Bad::MissingSuccessor {
                    input: 0,
                    successor: 1
                })
            );
        }
    }

    #[test]
    fn old_read_and_exit_are_separate_from_the_guard_proof() {
        let words = code([0x8ca8_0000, 0x1100_0001, 0, 0]); // LW / BEQ t0,zero,12 / NOP / NOP
        let image = Image::<Cpu>::new(&words).prepare().unwrap();
        let entries = [ImageEntry {
            point: 0,
            locations: &[T0, A1],
            inputs: &[(T0, 0), (A1, 0x200)],
        }];
        let policy = Policy {
            readable: &[span(0x200, 4)],
            ..Policy::default()
        };
        let contract = ImageContract {
            exits: &[(site(3), External(16))],
            old_reads: &[],
        };
        let read = PendingRead {
            producer: 0,
            input: 1,
            location: T0,
        };
        assert!(
            matches!(image.verify_guarded_complete(&entries,&policy,&contract),Err(CompletionError::Pending{entry:0,read:r}) if r==read)
        );
        let contract = ImageContract {
            old_reads: &[(0, read)],
            ..contract
        };
        let report = image
            .verify_guarded_complete(&entries, &policy, &contract)
            .unwrap();
        let g = report.analyses()[0].guarded();
        assert_eq!(g.branch_taken(1), Some(true));
        assert_eq!(g.values_before(2, &T0), None);
        image
            .check_certified_complete(&entries, &[g.certificate()], &policy, &contract)
            .unwrap();
    }
}

#[cfg(feature = "allegrex-core")]
#[test]
fn a_folded_likely_branch_is_not_a_straight_line_insertion() {
    use allegrex::{
        Allegrex, AnalysisPoint, GeneralRegister, Location::GeneralRegister as G, VfpuPrefixState,
        decode_word,
    };
    use program_analysis::guarded::ScratchError;
    let point = AnalysisPoint::new(0, VfpuPrefixState::inactive());
    let code = [(0, decode_word(0, 0).unwrap())];
    let analysis = RegisterAnalysis::<Allegrex>::analyze(&code, point, &[]).unwrap();
    // Both BNEL zero,zero and BLTZALL zero skip the word at PC+4.
    // Declaring ra as output cannot authorize this control effect.
    for word in [0x5400_0001, 0x0412_0001] {
        let ins = decode_word(word, 0).unwrap();
        assert_eq!(
            analysis.verify_scratch_before(0, &[ins], &[G(GeneralRegister::RA)], |_, _| false),
            Err(ScratchError::NotSequential(0))
        );
    }
}
