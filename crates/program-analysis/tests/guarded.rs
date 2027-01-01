//! Regression boundaries for the opt-in graph. The safe ranges come
//! from the instruction sequence and the independently declared inputs.

#[cfg(feature = "sh2-core")]
mod superh {
    use program_analysis::{
        ByteSpan, RegisterAnalysis,
        memory::{Policy, Violation},
    };
    use sh2::{Instruction::*, Location, Register, Sh2, SrField};

    const BASE: Location = Location::Register(Register::R1);
    const T: Location = Location::SrField(SrField::T);

    #[test]
    fn a_flag_producer_replaces_the_selected_input_when_it_writes_that_register() {
        // CLRT merges the two inputs under the same T. SHLL extracts
        // the old bit 31. Both words change sign after the shift.
        let r = Register::R1;
        let left = Location::Register(Register::R2);
        let right = Location::Register(Register::R3);
        let store = MovBStore {
            rn: r,
            rm: Register::R0,
        };
        let code = [
            (0, Bf { disp: 2 }),
            (
                2,
                MovReg {
                    rn: r,
                    rm: Register::R2,
                },
            ),
            (4, Bra { disp: 1 }),
            (6, Nop),
            (
                8,
                MovReg {
                    rn: r,
                    rm: Register::R3,
                },
            ),
            (10, ClrT),
            (12, Shll { rn: r }),
            (14, Bt { disp: 1 }),
            (16, store),
            (20, store),
        ];
        let q = RegisterAnalysis::<Sh2>::analyze_with_inputs(
            &code,
            0,
            &[BASE, left, right],
            &[(left, 0x8000_0001), (right, 0x4000_0002)],
        )
        .unwrap();
        let p = q.guarded();
        for (input, expected) in [(8, 0x8000_0004), (9, 2)] {
            let i = (0..code.len())
                .find(|&i| q.graph().input_index(i) == Some(input))
                .unwrap();
            assert_eq!(p.values_before(i, &BASE), Some(vec![expected]));
        }
    }

    #[test]
    fn an_oversized_product_loses_the_split_and_retains_the_unresolved_store() {
        // AND #31,R0 / MOV R0,R1 / MOV R2,R0 / AND #15,R0 /
        // CMP/EQ R0,R1 / MOV.B R2,@(R0,R1). The 32x16 pairs exceed
        // the expression budget. Both equality results remain possible.
        let code = [0xc91f, 0x6103, 0x6023, 0xc90f, 0x3100, 0x0124]
            .into_iter()
            .enumerate()
            .map(|(j, w)| (2 * j as u32, sh2::decode_word(w).unwrap()))
            .collect::<Vec<_>>();
        let q =
            RegisterAnalysis::<Sh2>::analyze(&code, 0, &[Location::Register(Register::R0), BASE])
                .unwrap();
        let guarded = q.guarded();
        assert_eq!(guarded.flags_before(5), Some(3));
        let policy = Policy {
            writable: &[ByteSpan::new(0, 47).unwrap()],
            ..Policy::default()
        };
        assert!(matches!(
            guarded.verify_memory(&policy),
            Err(Violation::Operand {
                input: 5,
                reason: program_analysis::memory::Reason::Address(
                    program_analysis::alignment::Error::Unresolved
                ),
                ..
            })
        ));
    }

    #[test]
    fn a_slot_store_must_pass_even_on_the_sequential_arm() {
        // The only successor is at PC+4, also the target of displacement
        // zero. Both BT/S outcomes reach the slot and that same successor.
        for first in [ClrT, SetT] {
            let code = [
                (
                    4,
                    MovBStore {
                        rn: Register::R1,
                        rm: Register::R0,
                    },
                ),
                (6, Nop),
                (0, first),
                (2, Bts { disp: 0 }),
            ];
            let q =
                RegisterAnalysis::<Sh2>::analyze_with_inputs(&code, 0, &[BASE], &[(BASE, 0x4000)])
                    .unwrap();
            let checked = q.guarded();
            assert!(checked.reachable(2));
            assert!(checked.reachable(3));
            assert_eq!(checked.branch_taken(1), Some(first == SetT));
            assert_eq!(checked.branch_taken(2), None);
            assert!(matches!(
                checked.verify_memory(&Policy::default()),
                Err(Violation::Operand { input: 0, .. })
            ));
        }
    }

    #[test]
    fn a_backedge_to_entry_cannot_replace_the_independent_entry() {
        // T=0 takes the store immediately. T=1 increments the pointer
        // exactly once, clears T and returns to the entry comparison.
        let code = [
            (0, Bf { disp: 2 }),
            (
                2,
                AddImm {
                    rn: Register::R1,
                    imm: 4,
                },
            ),
            (4, ClrT),
            (6, Bf { disp: -5 }),
            (
                8,
                MovBStore {
                    rn: Register::R1,
                    rm: Register::R0,
                },
            ),
        ];
        let q =
            RegisterAnalysis::<Sh2>::analyze_with_inputs(&code, 0, &[BASE, T], &[(BASE, 0x4000)])
                .unwrap();
        let guarded = q.guarded();
        let store = (0..code.len())
            .find(|&i| q.graph().input_index(i) == Some(4))
            .unwrap();
        assert_eq!(guarded.flags_before(0), Some(0b11));
        assert_eq!(guarded.values_before(store, &T), Some(vec![0]));
        assert_eq!(
            guarded.values_before(store, &BASE),
            Some(vec![0x4000, 0x4004])
        );
        let allowed = [0x4000, 0x4004].map(|p| ByteSpan::new(p, 1).unwrap());
        let mut policy = Policy {
            writable: &allowed,
            ..Policy::default()
        };
        guarded.verify_memory(&policy).unwrap();
        for denied in &allowed {
            policy.protected = std::slice::from_ref(denied);
            assert!(matches!(
                guarded.verify_memory(&policy),
                Err(Violation::Operand { input: 4, .. })
            ));
        }
    }

    #[test]
    fn a_literal_load_can_decide_a_branch_but_an_opaque_call_cannot_resume() {
        // A supplied big-endian literal of -1 makes CMP/PL false.
        let code = [
            (
                0,
                MovLPcRel {
                    rn: Register::R1,
                    disp: 3,
                },
            ),
            (2, CmpPl { rn: Register::R1 }),
            (4, Bt { disp: 1 }),
            (6, Bsr { disp: 2 }),
            (8, Nop),
            (
                10,
                MovBStore {
                    rn: Register::R1,
                    rm: Register::R0,
                },
            ),
        ];
        let q = RegisterAnalysis::<Sh2>::analyze_with_literals(
            &code,
            0,
            &[BASE],
            &[(16, u32::MAX.to_be_bytes())],
        )
        .unwrap();
        let p = q.guarded();
        assert_eq!(p.branch_taken(2), Some(false));
        let store = (0..code.len())
            .find(|&i| q.graph().input_index(i) == Some(5))
            .unwrap();
        assert!(!p.reachable(store));
        assert_eq!(p.flags_before(store), Some(0));
        assert_eq!(p.executes(store), None);
        assert_eq!(p.memory_cases(store), Some(vec![]));
        assert_eq!(p.flags_before(usize::MAX), None);
        assert_eq!(p.memory_cases(usize::MAX), None);
        let policy = Policy {
            readable: &[ByteSpan::new(16, 4).unwrap()],
            ..Policy::default()
        };
        assert!(q.verify_memory(&policy).is_err());
        p.verify_memory(&policy).unwrap();
        assert_eq!(q.graph().opaque_exits().count(), 1);
    }
}

#[cfg(feature = "rp2a03")]
#[test]
fn a_join_retains_the_index_correlated_with_carry_until_carry_is_written() {
    use program_analysis::{
        ByteSpan, RegisterAnalysis,
        memory::{Policy, Violation},
    };
    use rp2a03::{Location::Register, RegisterLocation::X, Rp2A03, decode_bytes};
    let x = Register(X);
    // Both paths reach the second BCC. On the carry-set path X=3,
    // on the carry-clear path X=7. CLC erases this distinction.
    for op in [0xea, 0x18] {
        let code = [
            (0, &[0x90, 5][..]),    // BCC 7
            (2, &[0xa2, 3]),        // LDX #3
            (4, &[0x4c, 9, 0]),     // JMP 9
            (7, &[0xa2, 7]),        // LDX #7
            (9, &[op]),             // NOP / CLC
            (10, &[0x90, 6]),       // BCC 18
            (12, &[0x9d, 0, 0x20]), // STA $2000,X
            (15, &[0x4c, 21, 0]),   // JMP 21
            (18, &[0x9d, 0, 0x30]), // STA $3000,X
        ]
        .map(|(pc, bytes)| (pc, decode_bytes(bytes).unwrap()));
        let analysis = RegisterAnalysis::<Rp2A03>::analyze(&code, 0, &[x]).unwrap();
        let index = |n| {
            (0..code.len())
                .find(|&i| analysis.graph().input_index(i) == Some(n))
                .unwrap()
        };
        let guarded = analysis.guarded();
        let allowed = [0x2003, 0x3007].map(|a| ByteSpan::new(a, 1).unwrap());
        let policy = Policy {
            writable: &allowed,
            ..Policy::default()
        };
        assert!(analysis.verify_memory(&policy).is_err());
        assert_eq!(guarded.values_before(index(4), &x), Some(vec![3, 7]));
        if op == 0xea {
            assert_eq!(guarded.branch_taken(index(5)), None);
            assert_eq!(guarded.values_before(index(6), &x), Some(vec![3]));
            assert_eq!(guarded.values_before(index(8), &x), Some(vec![7]));
            guarded.verify_memory(&policy).unwrap();
        } else {
            assert_eq!(guarded.branch_taken(index(5)), Some(true));
            assert!(!guarded.reachable(index(6)));
            assert_eq!(guarded.values_before(index(8), &x), Some(vec![3, 7]));
            assert!(matches!(
                guarded.verify_memory(&policy),
                Err(Violation::Operand { input: 8, .. })
            ));
        }
    }
}

#[cfg(feature = "w65c816")]
#[test]
fn an_unknown_high_byte_cannot_remove_a_wide_comparison_path() {
    use program_analysis::{RegisterAnalysis, memory::Policy};
    use w65c816::{
        AccumulatorView::*, AnalysisPoint, CodeLocation, CpuMode, Location::Register,
        RegisterLocation::Accumulator, W65C816M16X8, decode_bytes,
    };
    let mode = CpuMode::NATIVE_M16_X8;
    let at = |pc| CodeLocation::new(0, pc);
    let decode = |b: &[u8]| decode_bytes(b, mode.widths()).unwrap().instruction;
    let code = [
        (at(0), decode(&[0xa9, 0x34, 0x80])), // LDA #$8034
        (at(3), decode(&[0xc9, 0x34, 0x00])), // CMP #$0034
        (at(6), decode(&[0xd0, 4])),          // BNE 12
        (at(8), decode(&[0x8f, 0, 0, 1])),    // STA $010000
    ];
    for view in [Full, Low] {
        let analysis = RegisterAnalysis::<W65C816M16X8>::analyze(
            &code,
            AnalysisPoint::new(at(0), mode),
            &[Register(Accumulator(view))],
        )
        .unwrap();
        let guarded = analysis.guarded();
        assert_eq!(guarded.reachable(3), view == Low);
        assert_eq!(
            guarded.verify_memory(&Policy::default()).is_ok(),
            view == Full
        );
    }
}

#[cfg(feature = "sh4-core")]
#[test]
fn shifted_slot_status_reaches_the_target_under_the_selected_register_bank() {
    use program_analysis::{RegisterAnalysis, memory::Policy};
    use sh4::{
        AnalysisPoint, BankedRegister, FloatBank,
        GeneralRegisterBank::*,
        GeneralRegisterLocation::{Banked as Secondary, Primary as Main},
        Instruction::*,
        Location::General,
        Register, Sh4Pr1Sz1,
    };
    // The branch reads the selected R0's sign via T. SETT in its slot
    // changes the second branch at 8, never the decision at 2.
    let code = [
        (0, CmpPl { rn: Register::R0 }),
        (2, Bfs { disp: 1 }),
        (4, SetT),
        (
            6,
            MovBStore {
                rn: Register::R8,
                rm: Register::R1,
            },
        ),
        (8, Bt { disp: 2 }),
    ];
    let primary = General(Main(Register::R0));
    let secondary = General(Secondary(BankedRegister::R0));
    let address = General(Main(Register::R8));
    for (bank, taken) in [
        (Primary, Some(true)),
        (Banked, Some(false)),
        (Unknown, None),
    ] {
        let q = RegisterAnalysis::<Sh4Pr1Sz1>::analyze_with_inputs(
            &code,
            AnalysisPoint::for_profile::<Sh4Pr1Sz1>(0, bank, FloatBank::Primary),
            &[primary, secondary, address],
            &[(primary, u32::MAX), (secondary, 1), (address, 0x4000)],
        )
        .unwrap();
        let refined = q.guarded();
        assert_eq!(refined.branch_taken(1), taken);
        assert_eq!(refined.branch_taken(4), Some(true));
        assert_eq!(
            refined.verify_memory(&Policy::default()).is_ok(),
            taken == Some(true)
        );
    }
}

#[cfg(feature = "rp2a03")]
#[test]
fn a_new_comparison_separates_index_values_after_an_earlier_join() {
    use program_analysis::{ByteSpan, RegisterAnalysis, memory::Policy};
    use rp2a03::{Location::Register, RegisterLocation::X, Rp2A03, decode_bytes};
    // CLC forces the two paths to merge by C before CPX. The new
    // comparison must partition X as well as determining the new C.
    let code = [
        (0, &[0x90, 5][..]),    // BCC 7
        (2, &[0xa2, 3]),        // LDX #3
        (4, &[0x4c, 9, 0]),     // JMP 9
        (7, &[0xa2, 7]),        // LDX #7
        (9, &[0x18]),           // CLC
        (10, &[0xe0, 7]),       // CPX #7
        (12, &[0x90, 6]),       // BCC 20
        (14, &[0x9d, 0, 0x20]), // STA $2000,X
        (17, &[0x4c, 23, 0]),   // JMP 23
        (20, &[0x9d, 0, 0x30]), // STA $3000,X
    ]
    .map(|(pc, bytes)| (pc, decode_bytes(bytes).unwrap()));
    let q = RegisterAnalysis::<Rp2A03>::analyze(&code, 0, &[Register(X)]).unwrap();
    let writable = [0x2007, 0x3003].map(|a| ByteSpan::new(a, 1).unwrap());
    let policy = Policy {
        writable: &writable,
        ..Policy::default()
    };
    q.guarded().verify_memory(&policy).unwrap();
}
