//! Compare the actual write plan output to the code and pointer used in analysis.
//! A plan may faithfully install a different pointer to another legal buffer.
use expected_write::{FixedImagePlan, TypedSource, WriteSite};
use program_analysis::{
    ByteSpan,
    memory::{ExitSite, Image, ImageEntry, ImagePart, OutputError, Policy, StorageWindow},
};
use sh4::{
    AnalysisPoint, FloatBank, GeneralRegisterBank, Instruction as I, Location, Register as R,
    Sh4Pr0Sz0 as Cpu,
};

fn offset(address: u32) -> Option<usize> {
    // This fixture has a non-loadable eight-byte header.
    usize::try_from(address.checked_sub(0x8000)?)
        .ok()?
        .checked_add(8)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let code = [
        (0x8000, I::MovLPcRel { disp: 3, rn: R::R1 }),
        (
            0x8002,
            I::MovLStore {
                rm: R::R3,
                rn: R::R1,
            },
        ),
    ];
    let words = [(0x8010, 0x8020u32.to_le_bytes())];
    let image = Image::<Cpu>::new(&code).with_literals(&words).prepare()?;
    let entry =
        AnalysisPoint::for_profile::<Cpu>(0x8000, GeneralRegisterBank::Primary, FloatBank::Primary);
    let policy = Policy {
        readable: &[ByteSpan::new(0x8010, 4).unwrap()],
        writable: &[ByteSpan::new(0x8020, 8).unwrap()],
        protected: &[],
    };
    let pointer = Location::General(entry.general_register(R::R1));
    let windows = [StorageWindow {
        logical: ByteSpan::new(0x8000, 0x100).unwrap(),
        space: 0,
        offset: 0,
    }];
    let mapped = image.map_storage(&windows, &policy)?;
    let store = AnalysisPoint {
        location: 0x8002,
        ..entry
    };
    let report = mapped.verify_entries(&[
        ImageEntry {
            point: entry,
            locations: &[pointer],
            inputs: &[],
        },
        // The second entry skips the load. The caller supplies R1.
        ImageEntry {
            point: store,
            locations: &[pointer],
            inputs: &[(pointer, 0x8024)],
        },
    ])?;
    assert!(report.unreached_inputs().is_empty());
    assert!(report.opaque_exits().next().is_none());
    let continuation = AnalysisPoint {
        location: 0x8004,
        ..entry
    };
    assert_eq!(
        report.external_exits().collect::<Vec<_>>(),
        [0, 1].map(|entry| (
            ExitSite {
                entry,
                input: 1,
                slot_owner: None,
            },
            &continuation
        ))
    );
    for (case, index, address) in [(0, 1, 0x8020), (1, 0, 0x8024)] {
        let facts = &report.analyses()[case];
        assert_eq!(
            facts.memory_operands(index).unwrap()[0].bytes,
            Ok(ByteSpan::new(address, 4).unwrap())
        );
    }

    let original = [0; 32];
    for destination in [0x8020u32, 0x8024, 0x8000] {
        let mut plan = FixedImagePlan::new();
        let source = TypedSource::<Cpu>::encode(code.map(|(_, i)| i), |i| {
            0x8000u32.checked_add(u32::try_from(i).ok()?)
        })?;
        plan.code(
            WriteSite {
                id: "store",
                owner: "example",
                purpose: "load pointer and store",
                offset: 8,
                expected_original: &original[8..12],
            },
            "routine",
            source,
            |pc, index| offset(pc.checked_add(u32::try_from(index).ok()?)?),
        )?;
        plan.data(
            WriteSite {
                id: "pointer",
                owner: "example",
                purpose: "select buffer",
                offset: 24,
                expected_original: &original[24..28],
            },
            &destination.to_le_bytes(),
        )?;
        let output = plan.apply(&original)?;
        plan.audit(&original, &output)?;
        let check = image.check_output(&output, offset);
        if destination == 0x8020 {
            check?;
        } else {
            let error = check.unwrap_err();
            assert!(matches!(
                error,
                OutputError::Mismatch {
                    part: ImagePart::Literal(0x8010),
                    address: 0x8010,
                    offset: 24,
                    ..
                }
            ));
            println!("{error}");
        }
    }
    Ok(())
}
