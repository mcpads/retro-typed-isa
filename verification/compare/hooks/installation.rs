//! Compare the paired hook with a complete external image. Physical
//! storage keys and file offsets are independently supplied.
use super::Rows;
use checked_trampoline::{Error, Hook, Options};
use expected_write::{ExpectedWrite, ImageRegion, RegionKind, WriteIntent, WritePlan};
use sh2::{Instruction, Register, Sh2};
use std::ops::Range;

const N: usize = 40;
const PRE: u32 = 0xffe;
const SITE: u32 = 0x1000;
const BODY: u32 = 0x1100;

fn hook(original: &[u8]) -> Hook<'_, Sh2> {
    Hook {
        entry: SITE,
        trampoline: BODY,
        original,
        free: &[0xa5; 32],
        payload: &[Instruction::MovImm {
            rn: Register::R1,
            imm: 0x55,
        }],
        outputs: &[],
        stack_budget: 0,
        entries: &[],
        retained: &[],
    }
}

fn region(id: &str, range: Range<usize>, kind: RegionKind) -> ImageRegion {
    ImageRegion {
        id: id.into(),
        range,
        kind,
        reason: "synthetic file placement".into(),
    }
}

fn placement([p, s, b]: [u32; 3], pc: u32) -> Option<usize> {
    let offset = if pc >= BODY {
        b + pc - BODY
    } else if pc >= SITE {
        s + pc - SITE
    } else {
        p + pc - PRE
    };
    Some(offset as usize)
}

fn image(rows: &mut Rows, n: u32, positions: [u32; 3]) {
    let [p, s, b] = positions;
    let record = rows.expected("hook-image", &[n, p, s, b]);
    assert_eq!(record.len(), 2 + 3 * N);
    let bytes = |from: usize| {
        record[from..from + N]
            .iter()
            .map(|&v| u8::try_from(v).unwrap())
            .collect::<Vec<_>>()
    };
    let input = bytes(2);
    let expected = bytes(2 + N);
    let mutable = bytes(2 + 2 * N);
    let original = (1..=n as u8).flat_map(|i| [0xe1, i]).collect::<Vec<_>>();
    let h = hook(&original);
    let opts = Options {
        preceding: Some(&[0, 9]),
        ..Options::default()
    };
    let at = |pc: &u32| placement(positions, *pc);
    let prepared = h
        .prepare_writes(&opts, |pc| *pc, |_| None, at, "pair")
        .unwrap();
    let span = |start: u32, len: u32| start as usize..(start + len) as usize;
    let prior = span(p, 2);
    let site = span(s, record[0]);
    let body = span(b, record[1]);
    let layout = WritePlan::new()
        .region(region("prior", prior.clone(), RegionKind::Data))
        .region(region("site", site.clone(), RegionKind::MachineCode))
        .region(region("body", body.clone(), RegionKind::MachineCode));
    let plan = prepared.add_to(layout.clone());
    assert_eq!(plan.writes.len(), 2);
    plan.check_source_inventory(["pair.site", "pair.body"])
        .unwrap();
    for (i, range) in [site, body].into_iter().enumerate() {
        let w = &plan.writes[i];
        assert_eq!(w.offset, range.start);
        assert_eq!(w.expected_original, input[range.clone()]);
        assert_eq!(w.replacement, expected[range]);
        let mut changed = plan.clone();
        changed.writes[i].id.push('x');
        assert!(changed.apply(&input, Some(&prepared)).is_err());
        assert!(changed.audit(&input, &expected, Some(&prepared)).is_err());
        let mut omitted = plan.clone();
        omitted.writes.remove(i);
        assert!(
            omitted
                .check_source_inventory(["pair.site", "pair.body"])
                .is_err()
        );
        let mut missing = layout.clone();
        missing.regions.remove(1 + i);
        assert!(prepared.apply(&input, missing.clone()).is_err());
        assert!(prepared.audit(&input, &expected, missing).is_err());
    }
    assert_eq!(prepared.apply(&input, layout.clone()).unwrap(), expected);
    prepared.audit(&input, &expected, layout.clone()).unwrap();
    for i in 0..N {
        let mut altered = expected.clone();
        altered[i] ^= 1;
        assert!(
            prepared.audit(&input, &altered, layout.clone()).is_err(),
            "altered image at {i}"
        );
        let mut other = input.clone();
        other[i] ^= 1;
        let result = prepared.apply(&other, layout.clone());
        if mutable[i] == 1 {
            assert_eq!(result.unwrap(), altered);
            prepared.audit(&other, &altered, layout.clone()).unwrap();
        } else {
            assert!(result.is_err(), "stale input at {i}");
            assert!(prepared.audit(&other, &expected, layout.clone()).is_err());
        }
    }
    // A separate valid data edit changes the predecessor, or attempts
    // to repair one already stale in the baseline. Both are forbidden.
    for i in prior {
        for repair in [false, true] {
            let mut source = input.clone();
            let mut output = expected.clone();
            if repair {
                source[i] ^= 1;
            } else {
                output[i] ^= 1;
            }
            let extra = layout.clone().write(ExpectedWrite {
                id: "extra".into(),
                owner: "other".into(),
                purpose: "edit predecessor".into(),
                offset: i,
                expected_original: vec![source[i]],
                replacement: vec![output[i]],
                intent: WriteIntent::Data,
            });
            // Validate the interfering data claim on its own.
            assert_eq!(extra.apply(&source, None).unwrap()[i], output[i]);
            assert!(prepared.apply(&source, extra.clone()).is_err());
            assert!(prepared.audit(&source, &output, extra).is_err());
        }
    }

    for (origin, len) in [(PRE, 2), (SITE, record[0]), (BODY, record[1])] {
        for pc in origin..origin + len {
            for replacement in [None, Some(usize::MAX), Some(at(&pc).unwrap() + 1)] {
                let gap = |a: &u32| if *a == pc { replacement } else { at(a) };
                assert!(matches!(
                    h.prepare_writes(&opts, |a| *a, |_| None, gap, "pair"),
                    Err(Error::Image)
                ));
            }
            let alias = |a: &u32| {
                if *a == pc {
                    if origin == SITE { BODY } else { SITE }
                } else {
                    *a
                }
            };
            assert!(matches!(
                h.prepare_writes(&opts, alias, |_| None, at, "pair"),
                Err(Error::Overlap)
            ));
        }
    }
    // The unused free suffix is not a required input to the image map.
    h.prepare_writes(
        &opts,
        |a| *a,
        |_| None,
        |a| at(a).filter(|_| *a < BODY + record[1]),
        "pair",
    )
    .unwrap();
}

pub(super) fn compare(rows: &mut Rows) {
    for n in 2..=5 {
        for coords in [[1, 4, 20], [38, 26, 2]] {
            image(rows, n, coords);
        }
    }
    let h = hook(&[0xe1, 1, 0xe1, 2, 0xe1, 3, 0xe1, 4]);
    let opts = Options {
        preceding: Some(&[0, 9]),
        ..Options::default()
    };
    for p in [0, 6, 13, 21] {
        for s in 0..19 {
            for b in 0..23 {
                let key = [p, s, b];
                let ok =
                    match h.prepare_writes(&opts, |a| *a, |_| None, |a| placement(key, *a), "pair")
                    {
                        Ok(_) => true,
                        Err(Error::Overlap) => false,
                        Err(e) => panic!("{key:?}: {e}"),
                    };
                rows.check("hook-layout", &key, [ok.into()]);
            }
        }
    }
}
