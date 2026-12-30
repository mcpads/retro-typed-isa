//! NEC VR43xx and EE integer branches. The three placed profiles have
//! different register views, location widths and instruction byte order.
use super::Rows;
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    guarded::GuardedProfile,
    memory::{Image, Policy},
};
use typed_isa_core::LocatedPoint;

type Pair = [Option<u32>; 2];

fn run<S: GuardedProfile>(
    rows: &mut Rows,
    cpu: u32,
    at: S::AnalysisPoint,
    names: [S::Location; 4],
    high: Option<[S::Location; 4]>,
    inputs: &[(Pair, Pair)],
) where
    S::CodeLocation: std::hash::Hash + From<u32> + program_analysis::memory::ImageAddress,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::SemanticError: std::fmt::Debug,
{
    let mut tracked = names.to_vec();
    if let Some(ref h) = high {
        tracked.extend_from_slice(h);
    }
    for &(x, y) in inputs {
        let mut seed = vec![(names[2].clone(), 0x2000), (names[3].clone(), 0x2220)];
        if let Some(ref h) = high {
            seed.push((h[3].clone(), 0));
        }
        for (i, [lo, hi]) in [x, y].into_iter().enumerate() {
            if let Some(n) = lo {
                seed.push((names[i].clone(), n));
            }
            if let (Some(h), Some(n)) = (&high, hi) {
                seed.push((h[i].clone(), n));
            }
        }
        // rs=a0, rt=a1 for equality. Target pc+12.
        for op in [
            0x1085, 0x5085, 0x1485, 0x5485, 0x0480, 0x0482, 0x0481, 0x0483, 0x1880, 0x5880, 0x1c80,
            0x5c80, 0x0490, 0x0492, 0x0491, 0x0493,
        ] {
            let branch = (op << 16) | 2;
            // SW zero,0(a2) in the slot, SW zero,4(a2) at pc+8.
            let body = [
                (0x1000, branch),
                (0x1004, 0xacc0_0000),
                (0x1008, 0xacc0_0004),
                (0x100c, 0),
            ]
            .map(|(pc, word): (u32, u32)| {
                let pc = S::CodeLocation::from(pc);
                let bytes = if cpu == 2 {
                    word.to_le_bytes()
                } else {
                    word.to_be_bytes()
                };
                let ins = S::decode_one(&bytes, &pc).unwrap().into_instruction();
                assert_eq!(S::encode_one(&ins, &pc).unwrap().as_slice(), bytes);
                (pc, ins)
            });
            let base =
                RegisterAnalysis::<S>::analyze_with_inputs(&body, at.clone(), &tracked, &seed)
                    .unwrap();
            let g = base.guarded();
            let image = Image::<S>::new(&body).prepare().unwrap();
            let index = |input| {
                (0..body.len())
                    .find(|&i| base.graph().input_index(i) == Some(input))
                    .unwrap()
            };
            let ra = g.values_after(index(0), &names[3]).unwrap();
            assert_eq!(ra.len(), 1);
            if let Some(ref h) = high {
                assert_eq!(g.values_after(index(0), &h[3]), Some(vec![0]));
            }
            let mut result = vec![
                g.branch_taken(index(0)).map_or(2, u32::from),
                u32::from(g.reachable(index(1))),
                u32::from(g.reachable(index(2))),
                ra[0],
            ];
            let cert = g.certificate();
            for (start, len) in [(0x2010, 1), (0x2000, 4), (0x2004, 4), (0x2000, 8)] {
                let policy = Policy {
                    writable: &[ByteSpan::new(start, len).unwrap()],
                    ..Policy::default()
                };
                let ok = g.verify_memory(&policy).is_ok();
                assert_eq!(cert.check(&base, &policy).is_ok(), ok);
                assert_eq!(
                    image
                        .verify_guarded(at.clone(), &tracked, &seed, &policy)
                        .is_ok(),
                    ok
                );
                result.push(u32::from(ok));
            }
            let mut key = vec![cpu, branch];
            for word in x.into_iter().chain(y) {
                key.extend([u32::from(word.is_some()), word.unwrap_or_default()]);
            }
            rows.check("wide-branch", &key, result);
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    use vr4300::{
        AnalysisPoint, GeneralRegister as R, Location::GeneralRegister as G, Vr4300Fr0, Vr4300Fr1,
    };
    let tracked = [R::A0, R::A1, R::A2, R::RA].map(G);
    let word = |n: u32| [Some(n), Some(((n as i32) >> 31) as u32)];
    let missing = [None, None];
    let vr = [
        (word(0), word(0)),
        (word(1), word(0)),
        (word(u32::MAX), word(u32::MAX)),
        (word(0x8000_0000), word(0)),
        (missing, word(1)),
        (word(1), missing),
    ];
    run::<Vr4300Fr0>(rows, 0, AnalysisPoint::new(0x1000), tracked, None, &vr);
    run::<Vr4300Fr1>(rows, 1, AnalysisPoint::new(0x1000), tracked, None, &vr);
    use r5900::{GeneralRegister as E, GeneralStorage, Location::General, R5900};
    let parts = |byte_offset| {
        [E::A0, E::A1, E::A2, E::RA].map(|register| {
            General(GeneralStorage {
                register,
                byte_offset,
                byte_len: 4,
            })
        })
    };
    let ee = [
        (word(0), word(0)),
        ([Some(0), Some(1)], word(0)),
        ([Some(0x8000_0000), Some(0)], word(0)),
        ([Some(1), Some(0x8000_0000)], [Some(1), Some(0x8000_0000)]),
        ([None, Some(0)], word(0)),
        ([None, Some(1)], [None, Some(0)]),
        ([None, Some(u32::MAX)], [None, Some(u32::MAX)]),
        ([Some(0), None], [Some(0), None]),
        ([Some(1), None], [Some(0), None]),
        (missing, [Some(1), Some(1)]),
    ];
    run::<R5900>(
        rows,
        2,
        r5900::AnalysisPoint::new(0x1000),
        parts(0),
        Some(parts(4)),
        &ee,
    );
}
