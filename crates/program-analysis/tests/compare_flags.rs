//! Branch decisions observe incoming status in graph order.
//! Both successors remain present even when the predicate is known.

#[cfg(feature = "sh2-core")]
mod sh2_tests {
    use program_analysis::RegisterAnalysis;
    use sh2::{Instruction::*, Location, Register, Sh2, SrField};

    const T: Location = Location::SrField(SrField::T);

    #[test]
    fn decision_precedes_the_slot_and_slot_updates_both_destinations() {
        let code = [
            (
                0,
                MovImm {
                    rn: Register::R0,
                    imm: -1,
                },
            ),
            (2, CmpEqImm { imm: -1 }),
            (4, Bts { disp: 1 }),
            (6, ClrT),
            (8, Bt { disp: 4 }),
            (10, Bf { disp: 4 }),
        ];
        let q = RegisterAnalysis::<Sh2>::analyze(&code, 0, &[Location::Register(Register::R0), T])
            .unwrap();
        assert_eq!(q.branch_taken(2), Some(true));
        assert_eq!(q.graph().slot_owner(3), Some(2));
        assert_eq!(q.graph().successors(3), Some(&[4, 5][..]));
        assert_eq!(q.branch_taken(4), Some(false));
        assert_eq!(q.branch_taken(5), Some(true));
        assert_eq!(q.branch_taken(3), None);
        assert_eq!(q.branch_taken(usize::MAX), None);
    }

    #[test]
    fn whole_status_and_unknown_sources_replace_prior_t() {
        for op in [
            LdcSr { rm: Register::R0 },
            CmpGe {
                rn: Register::R1,
                rm: Register::R2,
            },
            TstB { imm: 1 },
        ] {
            let code = [(0, SetT), (2, op), (4, Bf { disp: 4 })];
            let q = RegisterAnalysis::<Sh2>::analyze(&code, 0, &[T]).unwrap();
            assert_eq!(q.after(0, &T).unwrap().constant, Some(1));
            assert_eq!(q.branch_taken(2), None);
        }
    }

    #[test]
    fn conflicting_arms_and_untracked_flags_remain_unknown() {
        let code = [
            (0, SetT),
            (2, Bt { disp: 0 }),
            (4, ClrT),
            (6, Bt { disp: 2 }),
        ];
        let q = RegisterAnalysis::<Sh2>::analyze(&code, 0, &[T]).unwrap();
        assert_eq!(q.branch_taken(1), Some(true));
        assert_eq!(q.graph().successors(1), Some(&[2, 3][..]));
        assert_eq!(q.branch_taken(3), None);
        let untracked = RegisterAnalysis::<Sh2>::analyze(&code, 0, &[]).unwrap();
        assert_eq!(untracked.branch_taken(1), None);
    }
}

#[cfg(feature = "sh4-core")]
#[test]
fn sh4_reads_the_selected_bank_and_requires_known_operands() {
    use program_analysis::RegisterAnalysis;
    use sh4::{
        AnalysisPoint, BankedRegister, FloatBank, GeneralRegisterBank::*, GeneralRegisterLocation,
        Instruction::*, Location, Register, Sh4Pr0Sz0, SrField,
    };
    let point = |bank| AnalysisPoint::for_profile::<Sh4Pr0Sz0>(0, bank, FloatBank::Primary);
    let primary = Location::General(GeneralRegisterLocation::Primary(Register::R0));
    let other = Location::General(GeneralRegisterLocation::Banked(BankedRegister::R0));
    let t = Location::SrField(SrField::T);
    for (bank, expected) in [
        (Primary, Some(true)),
        (Banked, Some(false)),
        (Unknown, None),
    ] {
        let code = [
            (0, CmpPl { rn: Register::R0 }),
            (2, Bfs { disp: 1 }),
            (4, SetT),
        ];
        let q = RegisterAnalysis::<Sh4Pr0Sz0>::analyze_with_inputs(
            &code,
            point(bank),
            &[t, primary, other],
            &[(primary, u32::MAX), (other, 1)],
        )
        .unwrap();
        assert_eq!(q.branch_taken(1), expected);
        assert_eq!(q.after(2, &t).unwrap().constant, Some(1));
    }
}

#[cfg(feature = "rp2a03")]
mod rp_tests {
    use program_analysis::RegisterAnalysis;
    use rp2a03::{
        Location::{self, Register, Status},
        RegisterLocation::Accumulator,
        Rp2A03,
        StatusLocation::*,
        decode_bytes,
    };

    fn analyze(raw: &[&[u8]], tracked: &[Location]) -> RegisterAnalysis<Rp2A03> {
        let mut pc = 0u16;
        let code: Vec<_> = raw
            .iter()
            .map(|bytes| {
                let pair = (pc, decode_bytes(bytes).unwrap());
                pc += bytes.len() as u16;
                pair
            })
            .collect();
        RegisterAnalysis::analyze(&code, 0, tracked).unwrap()
    }

    #[test]
    fn compare_writes_nzc_and_preserves_unknown_v() {
        // $7f - $ff wraps to $80. SED and SEC do not affect CMP.
        let q = analyze(
            &[
                &[0xf8],
                &[0x38],
                &[0xa9, 0x7f],
                &[0xc9, 0xff],
                &[0x30, 7],
                &[0x50, 7],
            ],
            &[
                Register(Accumulator),
                Status(Negative),
                Status(Overflow),
                Status(Carry),
                Status(Zero),
            ],
        );
        assert_eq!(q.branch_taken(4), Some(true));
        assert_eq!(q.before(4, &Status(Carry)).unwrap().constant, Some(0));
        assert_eq!(q.before(4, &Status(Zero)).unwrap().constant, Some(0));
        assert_eq!(q.branch_taken(5), None);
    }

    #[test]
    fn memory_compare_and_status_restore_cannot_use_stale_carry() {
        for op in [&[0xc5, 0x44][..], &[0x28]] {
            let q = analyze(&[&[0x38], op, &[0xb0, 1]], &[Status(Carry)]);
            assert_eq!(q.branch_taken(2), None);
        }
        assert_eq!(
            analyze(&[&[0x90, 2]], &[Status(Carry)]).branch_taken(0),
            None
        );
    }

    #[test]
    fn unknown_overflow_at_entry_allows_both_paths_to_the_carry_test() {
        // CLC, BVS +1, SEC, BCS +4
        let q = analyze(
            &[&[0x18], &[0x70, 1], &[0x38], &[0xb0, 4]],
            &[Status(Carry)],
        );
        assert_eq!(q.branch_taken(1), None);
        assert_eq!(q.branch_taken(3), None);
    }
}

#[cfg(feature = "w65c816")]
#[test]
fn wide_comparison_needs_the_high_byte_and_preserves_v() {
    use program_analysis::RegisterAnalysis;
    use w65c816::{
        AccumulatorView::*, AnalysisPoint, CodeLocation, CpuMode, Location::*, RegisterLocation::*,
        StatusLocation::*, W65C816M16X8, decode_bytes,
    };
    let mode = CpuMode::NATIVE_M16_X8;
    let at = |pc| CodeLocation::new(0, pc);
    let decode = |b: &[u8]| decode_bytes(b, mode.widths()).unwrap().instruction;
    let code = [
        (at(0), decode(&[0xe2, 0x40])),       // SEP #V
        (at(2), decode(&[0xa9, 0x34, 0x80])), // LDA #$8034
        (at(5), decode(&[0xc9, 0x34, 0x00])), // CMP #$0034
        (at(8), decode(&[0xd0, 6])),          // BNE
        (at(10), decode(&[0x70, 6])),         // BVS
    ];
    for (view, expected) in [(Low, None), (Full, Some(true))] {
        let q = RegisterAnalysis::<W65C816M16X8>::analyze(
            &code,
            AnalysisPoint::new(at(0), mode),
            &[Register(Accumulator(view)), Status(Zero), Status(Overflow)],
        )
        .unwrap();
        assert_eq!(q.branch_taken(3), expected);
        assert_eq!(q.branch_taken(4), Some(true));
    }
}

#[cfg(feature = "w65c816")]
#[test]
fn rep_and_sep_replace_only_selected_branch_inputs() {
    use program_analysis::RegisterAnalysis;
    use w65c816::{
        AnalysisPoint, CodeLocation, CpuMode,
        Location::Status,
        StatusLocation::{Carry, Negative, Overflow, Zero},
        W65C816M8X16, decode_bytes,
    };

    let mode = CpuMode::NATIVE_M8_X16;
    let pc = |off| CodeLocation::new(2, off);
    let op = |bytes: [u8; 2]| decode_bytes(&bytes, mode.widths()).unwrap().instruction;
    let status = [Negative, Overflow, Zero, Carry].map(Status);
    // The first instruction initializes all four tested bits. The
    // second replaces any subset, leaving M, X, D and I unchanged.
    for (first, second, initial) in [(0xe2, 0xc2, true), (0xc2, 0xe2, false)] {
        for mask in 0..=u8::MAX {
            if mask & !0xc3 != 0 {
                continue;
            }
            for (branch, bit) in [(0x30, 0x80), (0x70, 0x40), (0xf0, 2), (0xb0, 1)] {
                let code = [
                    (pc(0), op([first, 0xc3])),
                    (pc(2), op([second, mask])),
                    (pc(4), op([branch, 6])),
                ];
                let q = RegisterAnalysis::<W65C816M8X16>::analyze(
                    &code,
                    AnalysisPoint::new(pc(0), mode),
                    &status,
                )
                .unwrap();
                assert_eq!(q.branch_taken(2), Some(initial ^ (mask & bit != 0)));
            }
        }
    }
}
