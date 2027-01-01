//! Concrete destinations and byte spans from the source manuals.
//! Independent of the graph's successor order and the flag transfer code.

#![cfg(any(
    feature = "arm7tdmi",
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "rp2a03",
    feature = "w65c816"
))]
use program_analysis::{ByteSpan, RegisterAnalysis, memory::Policy};

fn stores<L>(cases: Vec<Vec<program_analysis::memory::Operand<'_, L>>>) -> Vec<(u32, u32)> {
    let mut spans = Vec::new();
    for case in cases {
        let [op] = case.as_slice() else {
            panic!("expected one store on each executing path");
        };
        assert_eq!(op.source.kind, typed_isa_core::AccessKind::Write);
        let bytes = op.bytes.unwrap();
        spans.push((bytes.first(), bytes.last()));
    }
    spans.sort_unstable();
    spans.dedup();
    spans
}

#[cfg(feature = "arm7tdmi")]
mod arm {
    use super::*;
    use arm7tdmi::{
        AnalysisPoint, Arm7TdmiArm, Location, ProcessorMode, Register, decode_arm_bytes,
    };
    use program_analysis::memory::Violation;

    const IRQ: AnalysisPoint = AnalysisPoint::arm(0x0300_0000, ProcessorMode::Irq);
    const BASE: u32 = 0x0200_0000;

    fn r(n: u8) -> Location {
        Location::Register(IRQ.register_location(Register::new(n).unwrap()))
    }

    fn analyze(words: &[u32], inputs: &[(Location, u32)]) -> RegisterAnalysis<Arm7TdmiArm> {
        let code = words
            .iter()
            .enumerate()
            .map(|(i, w)| {
                (
                    IRQ.location + 4 * i as u32,
                    decode_arm_bytes(&w.to_le_bytes()).unwrap(),
                )
            })
            .collect::<Vec<_>>();
        RegisterAnalysis::analyze_with_inputs(&code, IRQ, &[r(0), r(1), r(2)], inputs).unwrap()
    }

    #[test]
    fn branch_connects_each_address_to_its_own_store() {
        // ARM DDI 0084D §§4.2, 4.4, 4.5 and 4.9. The BEQ tests the
        // same Z that controls ADDNE. Its S bit is clear.
        let words = [
            0xe350_0000, // CMP r0,#0
            0x1281_1004, // ADDNE r1,r1,#4
            0x0a00_0001, // BEQ 20
            0xe581_2000, // STR r2,[r1]
            0xea00_0000, // B 24
            0xe581_3000, // STR r3,[r1]
        ];
        for input in [Some(0), Some(1), Some(u32::MAX), None] {
            let mut bindings = vec![(r(1), BASE)];
            if let Some(n) = input {
                bindings.push((r(0), n));
            }
            let facts = analyze(&words, &bindings);
            let g = facts.guarded();
            assert_eq!(g.branch_taken(2), input.map(|x| x == 0));
            for (source, start, active) in [
                (3, BASE + 4, input != Some(0)),
                (5, BASE, input.is_none_or(|n| n == 0)),
            ] {
                let i = (0..words.len())
                    .find(|&j| facts.graph().input_index(j) == Some(source))
                    .unwrap();
                assert_eq!(g.reachable(i), active);
                let expected: Vec<_> = active.then_some((start, start + 3)).into_iter().collect();
                assert_eq!(stores(g.memory_cases(i).unwrap()), expected);
                let policy = Policy {
                    writable: &[ByteSpan::new(BASE, 8).unwrap()],
                    protected: &[ByteSpan::new(start + 3, 1).unwrap()],
                    ..Policy::default()
                };
                assert_eq!(g.certificate().check(&facts, &policy).is_ok(), !active);
                match g.verify_memory(&policy) {
                    Ok(()) => assert!(!active),
                    Err(Violation::Operand { input, .. }) => {
                        assert!(active);
                        assert_eq!(input, source);
                    }
                    Err(e) => panic!("{e}"),
                }
            }
        }
    }

    #[test]
    fn rotate_and_adc_must_use_the_same_incoming_carry() {
        // §4.5. RRX(0) = C * 2^31, so adding zero and C yields
        // exactly 0 or 2^31+1. Only the aligned result satisfies EQ.
        let facts = analyze(
            &[0xe0b0_1062, 0x0581_3000], // ADCS r1,r0,r2,RRX / STREQ r3,[r1]
            &[(r(0), 0), (r(2), 0)],
        );
        let g = facts.guarded();
        assert_eq!(g.values_before(1, &r(1)), Some(vec![0, 0x8000_0001]));
        assert_eq!(stores(g.memory_cases(1).unwrap()), [(0, 3)]);
        let only_aligned = Policy {
            writable: &[ByteSpan::new(0, 4).unwrap()],
            ..Policy::default()
        };
        g.verify_memory(&only_aligned).unwrap();
        g.certificate().check(&facts, &only_aligned).unwrap();
    }

    #[test]
    fn a_loop_can_revisit_the_first_store_with_the_same_nzcv() {
        // STR / EOR r1,r1,#4 / BNE back. EOR toggles bit 2, leaving
        // NZCV alone. A third trip therefore returns to the first base.
        let facts = analyze(&[0xe581_2000, 0xe221_1004, 0x1aff_fffc], &[(r(1), BASE)]);
        let g = facts.guarded();
        assert_eq!(
            stores(g.memory_cases(0).unwrap()),
            [(BASE, BASE + 3), (BASE + 4, BASE + 7)]
        );
        let first_only = Policy {
            writable: &[ByteSpan::new(BASE, 4).unwrap()],
            ..Policy::default()
        };
        assert!(matches!(
            g.verify_memory(&first_only),
            Err(Violation::Operand { input: 0, .. })
        ));
    }
}

#[cfg(any(feature = "sh2-core", feature = "sh4-core"))]
#[test]
fn delayed_stores_see_the_post_slot_base_on_either_arm() {
    // SH-2 §6, SH-4 §9. The slot adds four on either route. The
    // target MOV.L also has a displacement of one longword.
    macro_rules! observe {
        ($cpu:ty, $at:expr, $decode:expr, $r1:expr, $t:expr) => {{
            for incoming in [false, true] {
                for take_on in [false, true] {
                    let producer = if incoming { 0x0018 } else { 0x0008 };
                    let branch = if take_on { 0x8d02 } else { 0x8f02 };
                    let code = [
                        (0, producer),
                        (2, branch),
                        (4, 0x7104),
                        (6, 0x2102),
                        (10, 0x1101),
                    ]
                    .map(|(pc, w)| (pc, $decode(w)));
                    let facts = RegisterAnalysis::<$cpu>::analyze_with_inputs(
                        &code,
                        $at,
                        &[$r1, $t],
                        &[($r1, 0x1000)],
                    )
                    .unwrap();
                    let g = facts.guarded();
                    let taken = incoming == take_on;
                    let start = if taken { 0x1008 } else { 0x1004 };
                    assert_eq!(g.branch_taken(1), Some(taken));
                    assert!(g.reachable(2));
                    let spans = (3..5)
                        .flat_map(|i| stores(g.memory_cases(i).unwrap()))
                        .collect::<Vec<_>>();
                    assert_eq!(spans, [(start, start + 3)], "{code:?}");
                    assert!(g.verify_memory(&Policy::default()).is_err());
                    let permitted = Policy {
                        writable: &[ByteSpan::new(start, 4).unwrap()],
                        ..Policy::default()
                    };
                    g.verify_memory(&permitted).unwrap();
                    g.certificate().check(&facts, &permitted).unwrap();
                }
            }
        }};
    }
    #[cfg(feature = "sh2-core")]
    {
        use sh2::{Location, Register, Sh2, SrField};
        let decode = |w: u16| sh2::decode_bytes(&w.to_be_bytes()).unwrap();
        observe!(
            Sh2,
            0,
            decode,
            Location::Register(Register::R1),
            Location::SrField(SrField::T)
        );
    }
    #[cfg(feature = "sh4-core")]
    {
        use sh4::{
            AnalysisPoint, BankedRegister, FloatBank, GeneralRegisterBank, GeneralRegisterLocation,
            Location, Sh4Pr1Sz1, Sh4Profile, SrField,
        };
        let at = AnalysisPoint::for_profile::<Sh4Pr1Sz1>(
            0,
            GeneralRegisterBank::Banked,
            FloatBank::Alternate,
        );
        let decode = |w: u16| sh4::decode_bytes(&w.to_le_bytes(), Sh4Pr1Sz1::FPSCR).unwrap();
        let r1 = Location::General(GeneralRegisterLocation::Banked(BankedRegister::R1));
        observe!(Sh4Pr1Sz1, at, decode, r1, Location::SrField(SrField::T));
    }
}

// MOS §4.2.1 and WDC Table 5-5. LDX may overwrite N and Z, but
// its incoming carry survives. Every path through BCS must take it.
#[cfg(any(feature = "rp2a03", feature = "w65c816"))]
macro_rules! compare_stores {
    ($facts:expr, $carry:expr, $set:expr, $clear:expr) => {{
        let facts = $facts;
        let g = facts.guarded();
        let k = |input| {
            (0..7)
                .find(|&i| facts.graph().input_index(i) == Some(input))
                .unwrap()
        };
        let carry: Option<bool> = $carry;
        assert_eq!(g.branch_taken(k(2)), carry.map(|b| !b));
        assert_eq!(g.branch_taken(k(4)), (carry != Some(false)).then_some(true));
        let mut expected = Vec::new();
        for (active, span) in [(carry != Some(false), $set), (carry != Some(true), $clear)] {
            if active {
                expected.push(span);
            }
        }
        expected.sort_unstable();
        assert_eq!(stores(g.memory_cases(k(6)).unwrap()), expected);
        let allowed = expected
            .iter()
            .map(|&(start, end)| ByteSpan::new(start, end - start + 1).unwrap())
            .collect::<Vec<_>>();
        let policy = Policy {
            writable: &allowed,
            ..Policy::default()
        };
        g.verify_memory(&policy).unwrap();
        g.certificate().check(&facts, &policy).unwrap();
        for span in &allowed {
            assert!(
                g.verify_memory(&Policy {
                    protected: &[ByteSpan::new(span.last(), 1).unwrap()],
                    ..policy
                })
                .is_err()
            );
        }
    }};
}

#[cfg(feature = "rp2a03")]
#[test]
fn rp_carry_selects_the_index_before_a_wrapping_absolute_store() {
    use rp2a03::{
        Location::{Register, Status},
        RegisterLocation::{Accumulator, X},
        Rp2A03,
        StatusLocation::{Carry, Negative, Overflow, Zero},
        decode_bytes,
    };
    let op = |bytes: &[u8]| decode_bytes(bytes).unwrap();
    let tracked = [
        Register(Accumulator),
        Register(X),
        Status(Carry),
        Status(Negative),
        Status(Overflow),
        Status(Zero),
    ];
    for value in [Some(0x7f), Some(0x80), Some(0xff), None] {
        let code = [
            (0, value.map_or_else(|| op(&[0xc0, 0]), |x| op(&[0xa9, x]))),
            (2, op(&[0xc9, 0x80])),
            (4, op(&[0x90, 4])),
            (6, op(&[0xa2, 1])),
            (8, op(&[0xb0, 2])),
            (10, op(&[0xa2, 5])),
            (12, op(&[0x9d, 0xfe, 0xff])),
        ];
        let facts = RegisterAnalysis::<Rp2A03>::analyze(&code, 0, &tracked).unwrap();
        compare_stores!(facts, value.map(|x| x >= 0x80), (0xffff, 0xffff), (3, 3));
    }
}

#[cfg(feature = "w65c816")]
#[test]
fn wide_compare_selects_a_byte_index_and_a_two_byte_long_store() {
    use w65c816::{
        AccumulatorView::Full,
        AnalysisPoint, CodeLocation, CpuMode,
        Location::{Register, Status},
        RegisterLocation::{Accumulator, X},
        StatusLocation::{Carry, Negative, Overflow, Zero},
        W65C816M16X8,
        Width::Eight,
        decode_bytes,
    };
    let mode = CpuMode::NATIVE_M16_X8;
    let pc = |off| CodeLocation::new(3, off);
    let op = |bytes: &[u8]| decode_bytes(bytes, mode.widths()).unwrap().instruction;
    let tracked = [
        Register(Accumulator(Full)),
        Register(X(Eight)),
        Status(Carry),
        Status(Negative),
        Status(Overflow),
        Status(Zero),
    ];
    for value in [Some(0x7fffu16), Some(0x8000), Some(0xffff), None] {
        let first = value.map_or_else(
            || op(&[0x89, 0, 0]),
            |x| {
                let [lo, hi] = x.to_le_bytes();
                op(&[0xa9, lo, hi])
            },
        );
        let code = [
            (pc(0), first),
            (pc(3), op(&[0xc9, 0, 0x80])),
            (pc(6), op(&[0x90, 4])),
            (pc(8), op(&[0xa2, 1])),
            (pc(10), op(&[0xb0, 2])),
            (pc(12), op(&[0xa2, 5])),
            (pc(14), op(&[0x9f, 0xfe, 0xff, 0x7e])),
        ];
        let facts = RegisterAnalysis::<W65C816M16X8>::analyze(
            &code,
            AnalysisPoint::new(pc(0), mode),
            &tracked,
        )
        .unwrap();
        compare_stores!(
            facts,
            value.map(|x| x >= 0x8000),
            (0x7e_ffff, 0x7f_0000),
            (0x7f_0003, 0x7f_0004)
        );
    }
}
