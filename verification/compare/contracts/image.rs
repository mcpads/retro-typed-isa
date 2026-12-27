//! Independently submit the model's output to audit, before calling apply.
use super::Rows;
use expected_write::{
    ExpectedWrite, FixedImagePlan, ImageRegion, RegionKind, ResizePlan, TypedSource, WriteIntent,
    WritePlan, WritePlanError as Error, WriteSite,
};
use z80::{Instruction, Z80};

pub(super) fn compare(rows: &mut Rows) {
    for before in [0, 4, 6] {
        let input: Vec<_> = (0x10..).take(before).collect();
        for after in 0..=7 {
            for locked in [false, true] {
                for a in 0..=14 {
                    for b in 0..=14 {
                        let args = [before as u32, after as u32, u32::from(locked), a, b];
                        let expected = rows.expected("image", &args);
                        let mut plan = layout(&input, after, locked, a, b);
                        check_image(&plan, &input, &expected, &args);
                        plan.writes.reverse();
                        plan.regions.reverse();
                        check_image(&plan, &input, &expected, &args);
                    }
                }
            }
        }
    }
    for target in [0, 0xff, 0x100, 0x1234, 0x8000, 0xffff] {
        for variant in 0..=6 {
            let result = rows.expected("pinned", &[u32::from(target), variant]);
            pinned(target, variant, &result);
        }
    }
}

fn layout(input: &[u8], after: usize, locked: bool, a: u32, b: u32) -> WritePlan {
    let mut plan = WritePlan::new();
    if input.len() != after {
        plan.resize = Some(ResizePlan {
            owner: "layout".into(),
            purpose: "adjust size".into(),
            expected_input_len: input.len(),
            output_len: after,
        });
    }
    let mut region = |id: &str, range, kind| {
        plan.regions.push(ImageRegion {
            id: id.into(),
            range,
            kind,
            reason: "partition output".into(),
        });
    };
    if locked {
        region("start", 0..1, RegionKind::Data);
        region("header", 1..2, RegionKind::Protected);
        if after > 2 {
            region("rest", 2..after, RegionKind::Data);
        }
    } else if after != 0 {
        region("all", 0..after, RegionKind::Data);
    }
    for (name, code) in [("left", a), ("right", b)] {
        if code == 0 {
            continue;
        }
        let offset = (code as usize - 1) / 2;
        let len = if code % 2 == 0 { 2 } else { 1 };
        plan.writes.push(ExpectedWrite {
            id: name.into(),
            owner: name.into(),
            purpose: "replace payload".into(),
            offset,
            expected_original: input.iter().skip(offset).take(len).copied().collect(),
            replacement: (offset..offset + len).map(|i| 0xa0 + i as u8).collect(),
            intent: WriteIntent::Data,
        });
    }
    plan
}

fn bytes(data: &[u32]) -> Vec<u8> {
    data.iter().map(|&n| u8::try_from(n).unwrap()).collect()
}

fn check_image(plan: &WritePlan, input: &[u8], expected: &[u32], args: &[u32]) {
    let [1, data @ ..] = expected else {
        let err = plan.apply(input, None).expect_err("invalid plan admitted");
        assert_eq!(plan.audit(input, &[], None), Err(err.clone()), "{args:?}");
        match err {
            Error::UnownedGrownByte { offset } => {
                assert_eq!(expected, [2, offset as u32], "{args:?}")
            }
            Error::RegionOutsideOutput { .. }
            | Error::ProtectedRegionOutsideOriginal { .. }
            | Error::WriteOutsideOutput { .. }
            | Error::WriteRegionOwnership { .. }
            | Error::ProtectedRegionWrite { .. }
            | Error::OverlappingWrites { .. } => assert_eq!(expected, [0], "{args:?}"),
            _ => panic!("unexpected failure for {args:?}: {err}"),
        }
        return;
    };
    let image = bytes(data);
    let audit = |out: &[u8]| plan.audit(input, out, None);
    assert_eq!(audit(&image), Ok(()), "{args:?}");
    assert_eq!(plan.apply(input, None).as_ref(), Ok(&image), "{args:?}");
    check_external(&image, audit, |i| {
        if args[2] == 1 && i == 1 {
            return Error::ProtectedRegionChanged {
                region_id: "header".into(),
            };
        }
        for w in &plan.writes {
            if (w.offset..w.offset + w.replacement.len()).contains(&i) {
                return Error::PlannedBytesMismatch {
                    write_id: w.id.clone(),
                };
            }
        }
        Error::UntrackedFinalDiff { offset: i }
    });
    // Break each immutable-input precondition independently.
    for (idx, write) in plan.writes.iter().enumerate() {
        let mut extra = plan.clone();
        extra.writes[idx].expected_original.push(0);
        assert!(
            matches!(extra.apply(input,None), Err(Error::OriginalLengthMismatch{write_id,..}) if write_id==write.id)
        );
        for pos in write.offset..write.offset + write.expected_original.len() {
            let mut stale = input.to_vec();
            stale[pos] ^= 1;
            let err = Error::OriginalBytesMismatch {
                write_id: write.id.clone(),
            };
            assert_eq!(plan.audit(&stale, &image, None), Err(err.clone()));
            assert_eq!(plan.apply(&stale, None), Err(err));
        }
    }
    if let Some(resize) = &plan.resize {
        let mut stale = plan.clone();
        stale.resize.as_mut().unwrap().expected_input_len += 1;
        assert_eq!(
            stale.apply(input, None),
            Err(Error::ResizeInputLengthMismatch {
                expected: resize.expected_input_len + 1,
                actual: input.len()
            })
        );
    } else {
        let invalid = plan.clone().resize(ResizePlan {
            owner: "layout".into(),
            purpose: "unchanged".into(),
            expected_input_len: input.len(),
            output_len: input.len(),
        });
        assert_eq!(
            invalid.apply(input, None),
            Err(Error::ResizeDoesNotChangeLength)
        );
    }
}

fn check_external(
    image: &[u8],
    audit: impl Fn(&[u8]) -> Result<(), Error>,
    mismatch: impl Fn(usize) -> Error,
) {
    let mut out = image.to_vec();
    for i in 0..image.len() {
        out[i] ^= 1;
        assert_eq!(audit(&out), Err(mismatch(i)));
        out[i] ^= 1;
    }
    out.push(0);
    for n in [image.len() + 1, image.len().saturating_sub(1)] {
        if n != image.len() {
            assert_eq!(
                audit(&out[..n]),
                Err(Error::OutputLengthMismatch {
                    expected: image.len(),
                    actual: n
                })
            );
        }
    }
}

fn pinned(target: u16, variant: u32, result: &[u32]) {
    let input = [0x40, 0, 0, 0, 0x55];
    let mut plan = FixedImagePlan::new();
    plan.protect_bytes("header", "code base", 0, &[0x40])
        .unwrap();
    let source = TypedSource::<Z80>::encode([Instruction::Jp(target)], |_| Some(0x8000)).unwrap();
    let code = plan.code(
        WriteSite {
            id: "jump",
            owner: "link",
            purpose: "select entry",
            offset: 1,
            expected_original: &[0; 3],
        },
        "entry",
        source,
        |pc, byte| {
            let pos = 1 + usize::from(pc.checked_sub(0x8000)?) + byte;
            if variant == 1 + byte as u32 {
                None
            } else {
                Some(pos + usize::from(variant == 4 + byte as u32))
            }
        },
    );
    let [1, data @ ..] = result else {
        assert_eq!(result, [0]);
        assert!(matches!(
            code,
            Err(Error::MachineCodeVerification {
                stage: "register source",
                ..
            })
        ));
        return;
    };
    code.unwrap();
    let image = bytes(data);
    plan.audit(&input, &image).unwrap();
    assert_eq!(plan.apply(&input).unwrap(), image);
    check_external(
        &image,
        |out| plan.audit(&input, out),
        |i| match i {
            0 => Error::ProtectedRegionChanged {
                region_id: "header".into(),
            },
            1..=3 => Error::PlannedBytesMismatch {
                write_id: "jump".into(),
            },
            _ => Error::UntrackedFinalDiff { offset: i },
        },
    );
    let mut stale = input;
    stale[0] ^= 1;
    let err = Error::ProtectedOriginalMismatch {
        id: "header".into(),
        offset: 0,
    };
    assert_eq!(plan.audit(&stale, &image), Err(err.clone()));
    assert_eq!(plan.apply(&stale), Err(err));
}
