//! DDI 0100I A4 and A7. Start at the instruction diagrams. Compare
//! the ordinary and guarded public projections with mathematical values.
use super::Rows;
use arm7tdmi::{AnalysisPoint, Arm7TdmiArm, Arm7TdmiThumb, Location, ProcessorMode, Register};
use arm946e_s::{Arm946EsArm, Arm946EsThumb};
use program_analysis::{ByteSpan, RegisterAnalysis, guarded::GuardedProfile, memory::Policy};

fn reg(n: u8) -> Location {
    let at = AnalysisPoint::thumb(0, ProcessorMode::Irq);
    Location::Register(at.register_location(Register::new(n).unwrap()))
}

fn products<
    S: GuardedProfile<AnalysisPoint = AnalysisPoint, CodeLocation = u32, Location = Location>,
>(
    rows: &mut Rows,
    v5: u32,
) {
    // Rm=r0, Rs=r1. Word result (and MLA addend) r2, long result r3:r2.
    for (opcode, wide, acc, signed) in [
        (0x0002_0190, 0, 0, 0),
        (0x0022_2190, 0, 1, 0),
        (0x0083_2190, 1, 0, 0),
        (0x00a3_2190, 1, 1, 0),
        (0x00c3_2190, 1, 0, 1),
        (0x00e3_2190, 1, 1, 1),
    ] {
        for s in [0, 1] {
            for cc in [14, 0] {
                let op = opcode | (cc << 28) | (s << 20);
                let code = [0xe354_0001u32, op, 0xe1a0_0000].map(|w| w.to_le_bytes());
                let code: [_; 3] = std::array::from_fn(|j| {
                    let pc = 4 * j as u32;
                    (pc, S::decode_one(&code[j], &pc).unwrap().into_instruction())
                });
                for (a, b, lo, hi) in [
                    (0, 0, 0, 0),
                    (1, 1, u32::MAX, u32::MAX),
                    (65536, 65536, 0, 0),
                    (u32::MAX, 2, 2, 0),
                    (0x8000_0000, u32::MAX, 7, 0x8000_0000),
                    (0x8000_0000, 0x8000_0000, 0, 0xc000_0000),
                    (u32::MAX, u32::MAX, 1, 2),
                ] {
                    for seed in [0, 1, 0x8000_0000] {
                        let args = [v5, wide, acc, signed, s, cc, a, b, lo, hi, seed];
                        let inputs = [
                            (reg(0), a),
                            (reg(1), b),
                            (reg(2), lo),
                            (reg(3), hi),
                            (reg(4), seed),
                        ];
                        let base = RegisterAnalysis::<S>::analyze_with_inputs(
                            &code,
                            AnalysisPoint::arm(0, ProcessorMode::Irq),
                            &inputs.map(|x| x.0),
                            &inputs,
                        )
                        .unwrap();
                        let g = base.guarded();
                        let word = |n| {
                            let values = g.values_after(1, &reg(n)).unwrap();
                            assert_eq!(values.len(), 1, "{args:?}");
                            if cc == 14 {
                                assert_eq!(
                                    base.after(1, &reg(n)).unwrap().constant,
                                    Some(values[0]),
                                    "{args:?}"
                                );
                            }
                            values[0]
                        };
                        rows.check(
                            "armProduct",
                            &args,
                            [
                                word(2),
                                word(3),
                                u32::from(g.flags_before(2).unwrap()),
                                u32::from(g.executes(1).unwrap()),
                            ],
                        );
                        g.certificate().check(&base, &Policy::default()).unwrap();
                    }
                }
            }
        }
    }
}

fn thumb<
    S: GuardedProfile<AnalysisPoint = AnalysisPoint, CodeLocation = u32, Location = Location>,
>(
    rows: &mut Rows,
    v5: u32,
) {
    // CMP r4,#1, producer, Bcc +2. Choose STR r2,[r3,#0] or
    // STR r2,[r3,#4]. Each path terminates separately with BX LR.
    let forms = (0..16u16).map(|n| 0x4008 + (n << 6)).chain([
        0x0008, 0x0808, 0x1008, 0x1840, 0x1a40, 0x1dc0, 0x1fc0, 0x20ff, 0x28ff, 0x30ff, 0x38ff,
        0x4540,
    ]);
    for op in forms {
        for (a, b) in [
            (0, 0),
            (1, 1),
            (0x7fff_ffff, 1),
            (0x8000_0000, u32::MAX),
            (u32::MAX, 32),
            (0x8000_0001, 33),
            (0x5555_5555, 256),
            (65536, 65536),
        ] {
            for seed in [0, 1, 0x8000_0000] {
                let inputs = [
                    (reg(0), a),
                    // Give the unused source a different value so a mistaken
                    // low-register CMP cannot stand in for CMP r0,r8.
                    (reg(1), if op == 0x4540 { !b } else { b }),
                    (reg(3), 0x100),
                    (reg(4), seed),
                    (reg(8), if op == 0x4540 { b } else { !b }),
                ];
                for cc in if op == 0x4288 { 0..14u16 } else { 1..3 } {
                    let args = [v5, u32::from(op), a, b, seed, u32::from(cc)];
                    let words = [
                        0x2c01,
                        op,
                        0xd001 | (cc << 8),
                        0x601a,
                        0x4770,
                        0x605a,
                        0x4770,
                    ];
                    let code: [_; 7] = std::array::from_fn(|j| {
                        let pc = 2 * j as u32;
                        (
                            pc,
                            S::decode_one(&words[j].to_le_bytes(), &pc)
                                .unwrap()
                                .into_instruction(),
                        )
                    });
                    let base = RegisterAnalysis::<S>::analyze_with_inputs(
                        &code,
                        AnalysisPoint::thumb(0, ProcessorMode::Irq),
                        &inputs.map(|x| x.0),
                        &inputs,
                    )
                    .unwrap();
                    let g = base.guarded();
                    let state = |input| {
                        let j = (0..7)
                            .find(|&j| base.graph().input_index(j) == Some(input))
                            .unwrap();
                        u32::from(g.flags_before(j).unwrap())
                    };
                    let (no, yes) = (state(3), state(5));
                    let words = g.values_after(1, &reg(0)).unwrap();
                    assert_eq!(words.len(), 1, "{args:?}");
                    rows.check("thumbArms", &args, [words[0], state(2), no, yes]);
                    assert_eq!(g.executes(2), Some(true));
                    assert_eq!(
                        g.branch_taken(2),
                        match (no, yes) {
                            (0, _) => Some(true),
                            (_, 0) => Some(false),
                            _ => None,
                        }
                    );
                    let cert = g.certificate();
                    for (end, flags) in [(0x103, no), (0x107, yes)] {
                        let policy = Policy {
                            readable: &[],
                            writable: &[ByteSpan::new(0x100, 8).unwrap()],
                            protected: &[ByteSpan::new(end, 1).unwrap()],
                        };
                        assert_eq!(g.verify_memory(&policy).is_ok(), flags == 0, "{args:?}");
                        assert_eq!(cert.check(&base, &policy).is_ok(), flags == 0, "{args:?}");
                    }
                }
            }
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    products::<Arm7TdmiArm>(rows, 0);
    products::<Arm946EsArm>(rows, 1);
    thumb::<Arm7TdmiThumb>(rows, 0);
    thumb::<Arm946EsThumb>(rows, 1);
}
