//! Control evidence for two distinct programs. No claimed arrival is
//! copied from the producer. Branch and write checks use raw halfwords.
use super::Rows;
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiThumb as V4, Flag, Location, ProcessorMode, Register, decode_thumb_bytes,
};
use arm946e_s::Arm946EsThumb as V5;
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    guarded::{GuardedCertificate, GuardedProfile, GuardedState},
    memory::Policy,
};

const AT: AnalysisPoint = AnalysisPoint::thumb(0, ProcessorMode::Irq);

fn r(n: u8) -> Location {
    Location::Register(AT.register_location(Register::new(n).unwrap()))
}

// A submitted invariant for CMP r4,#1 / MULS r0,r1,r0 / BCS exit / STR r2,[r3].
fn proposal(v5: bool, a: u32, b: u32, change: u32) -> GuardedCertificate {
    let state = |flags, word| GuardedState {
        flags,
        pending: None,
        values: [word, Some(b), Some(0x100), Some(1)]
            .map(|n| n.map(|x| vec![x]))
            .to_vec(),
    };
    let product = a.wrapping_mul(b);
    let nz = if product == 0 {
        4
    } else if product >= 1 << 31 {
        8
    } else {
        0
    };
    let mut flags = if v5 && change != 6 {
        vec![nz + 2]
    } else {
        vec![nz, nz + 2]
    };
    if change == 1 {
        flags.remove(0);
    }
    if change == 7 {
        for f in &mut flags {
            *f += 1;
        }
    }
    let proposed = if change == 2 { product ^ 1 } else { product };
    let branch = (!matches!(change, 4 | 5)).then_some(proposed);
    let store = (!matches!(change, 5 | 8)).then_some(proposed);
    GuardedCertificate {
        states: vec![
            (0..16).map(|f| state(f, Some(a))).collect(),
            vec![state(6, Some(a))],
            flags.iter().map(|&f| state(f, branch)).collect(),
            flags
                .into_iter()
                .filter(|f| change != 3 && f & 2 == 0)
                .map(|f| state(f, store))
                .collect(),
        ],
    }
}

fn claims<
    S: GuardedProfile<CodeLocation = u32, AnalysisPoint = AnalysisPoint, Location = Location>,
>(
    rows: &mut Rows,
    v5: bool,
) {
    let words = [0x2c01u16, 0x4348, 0xd200, 0x601a];
    let code: [_; 4] = std::array::from_fn(|j| {
        let pc = 2 * j as u32;
        (
            pc,
            S::decode_one(&words[j].to_le_bytes(), &pc)
                .unwrap()
                .into_instruction(),
        )
    });
    for (a, b) in [(65536, 65536), (3, 7), (1, 0x8000_0000)] {
        let sources = [(r(0), a), (r(1), b), (r(3), 0x100), (r(4), 1)];
        let base =
            RegisterAnalysis::<S>::analyze_with_inputs(&code, AT, &sources.map(|x| x.0), &sources)
                .unwrap();
        for grant in [false, true] {
            let deny = [ByteSpan::new(0x103, 1).unwrap()];
            let p = Policy {
                readable: &[],
                writable: &[ByteSpan::new(0x100, 4).unwrap()],
                protected: if grant { &[] } else { &deny },
            };
            for change in 0..9 {
                let cert = proposal(v5, a, b, change);
                let admitted = cert.check(&base, &p).is_ok();
                if change == 0 {
                    let g = base.guarded();
                    assert_eq!(g.verify_memory(&p).is_ok(), admitted);
                    assert_eq!(g.certificate().check(&base, &p).is_ok(), admitted);
                }
                rows.check(
                    "thumbClaims",
                    &[v5.into(), a, b, grant.into(), change],
                    [admitted.into()],
                );
            }
        }
    }
}

fn scratch(rows: &mut Rows) {
    // Read before write in ADDS, no r1 use in MOVS r5, or kill it in MOVS r1.
    let decode = |w: u16| decode_thumb_bytes(&w.to_le_bytes()).unwrap();
    let fragment = [decode(0x2101)];
    let ops = [0x2500, 0x2100, 0x3101];
    for z in [false, true] {
        for outside in [false, true] {
            for (i, &left) in ops.iter().enumerate() {
                for (j, &right) in ops.iter().enumerate() {
                    let cc = if z { 0xd001 } else { 0xd201 };
                    let code = [
                        (6, decode(right)),
                        (4, decode(0xe000)),
                        (2, decode(left)),
                        (0, decode(cc)),
                    ];
                    let base = RegisterAnalysis::<V4>::analyze(&code, AT, &[]).unwrap();
                    for allow in 0..4 {
                        let outputs: Vec<_> = [r(1), Location::Flag(Flag::Zero)]
                            .into_iter()
                            .enumerate()
                            .filter_map(|(n, l)| (allow & (1 << n) != 0).then_some(l))
                            .collect();
                        let ok = base
                            .verify_scratch_before(0, &fragment, &outputs, |at, l| {
                                assert_eq!(at.location, 8);
                                outside && *l == r(1)
                            })
                            .is_ok();
                        rows.check(
                            "thumbScratch",
                            &[z.into(), outside.into(), i as u32, j as u32, allow],
                            [ok.into()],
                        );
                    }
                }
            }
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    claims::<V4>(rows, false);
    claims::<V5>(rows, true);
    scratch(rows);
}
