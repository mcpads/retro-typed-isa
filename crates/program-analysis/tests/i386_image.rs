//! Intel 80386 PRM §§5.1, 6.3, 16.1 and 17. Descriptors are cached
//! inputs. Code and data may overlap even when their offsets differ.
use i386::{
    AddressSize::{Bits16, Bits32},
    AnalysisPoint, CodeLocation, I386Code16, I386Code32, I386Profile, Instruction, InterruptState,
    decode_bytes,
};
use program_analysis::{
    AnalysisError, ByteSpan,
    memory::{
        Image, ImageError, ImagePart, ImageRegion, MappedError, OutputError, Policy, Reason,
        StorageError, StorageTarget, StorageWindow, Violation,
        i386::{Segment, Segments},
    },
};

const CS: u16 = 0x18;
const PC: CodeLocation = CodeLocation::new(CS, 0x100);
const START: u32 = 0x4100;
const STORE: [u8; 5] = [0xa3, 0x40, 0, 0, 0]; // MOV [DS:40h],EAX
const DATA: u32 = 0x8040;

fn snapshot() -> Segments {
    let data = Segment {
        base: 0x8000,
        limit: 0x43,
    };
    Segments {
        cs_selector: CS,
        stack_address_size: Bits16,
        cs: Segment {
            base: 0x4000,
            limit: 0x1ff,
        },
        ds: data,
        ss: data,
        es: data,
        fs: data,
        gs: data,
    }
}

fn entry() -> AnalysisPoint {
    AnalysisPoint::new(PC, InterruptState::Disabled, Bits16)
}

fn decode<S: I386Profile>(raw: &[u8]) -> Instruction {
    decode_bytes(raw, S::CODE_MODE).unwrap().into_instruction()
}

fn span(at: u32, n: u32) -> ByteSpan {
    ByteSpan::new(at, n).unwrap()
}

#[test]
fn cs_and_ds_project_offsets_before_checking_self_modification() {
    let code = [(PC, decode::<I386Code32>(&STORE))];
    let image = Image::<I386Code32>::new(&code);
    let mut segments = snapshot();
    let policy = Policy {
        writable: &[ByteSpan::ALL],
        ..Default::default()
    };
    // Last data byte reaches the first instruction byte.
    segments.ds.base = START - 0x43;
    let prepared = image.prepare_i386(segments).unwrap();
    assert!(matches!(
        prepared.verify(entry(), &[], &[], &policy),
        Err(ImageError::Write {
            part: ImagePart::Instruction(0),
            address: START,
            ..
        })
    ));
    segments.ds.base -= 1;
    let disjoint = image.prepare_i386(segments).unwrap();
    disjoint.verify(entry(), &[], &[], &policy).unwrap();
    // Entry SS.B is independent of CS.D, even for an instruction using DS.
    let wrong = AnalysisPoint::new(PC, InterruptState::Disabled, Bits32);
    assert!(matches!(
        disjoint.verify(wrong, &[], &[], &policy),
        Err(ImageError::Memory(Violation::Missing { input: 0 }))
    ));
    // A later edit of the caller's snapshot never rebinds a prepared view.
    assert!(matches!(
        prepared.verify(entry(), &[], &[], &policy),
        Err(ImageError::Write { .. })
    ));
}

#[test]
fn linear_grants_and_region_exceptions_cover_the_entire_write() {
    let code = [(PC, decode::<I386Code32>(&STORE))];
    let body = Image::<I386Code32>::new(&code);
    let full = Policy {
        writable: &[span(DATA, 4)],
        ..Default::default()
    };
    let bytes = span(DATA - 2, 8);
    let grant = [span(DATA, 3)];
    let regions = [ImageRegion {
        bytes,
        exceptions: &grant,
    }];
    let image = body
        .with_regions(&regions)
        .prepare_i386(snapshot())
        .unwrap();
    assert!(matches!(
        image.verify(entry(), &[], &[], &full),
        Err(ImageError::Write {
            part: ImagePart::Region(0),
            address: DATA,
            ..
        })
    ));
    let regions = [ImageRegion {
        bytes,
        exceptions: full.writable,
    }];
    let image = Image::<I386Code32>::new(&code)
        .with_regions(&regions)
        .prepare_i386(snapshot())
        .unwrap();
    image.verify(entry(), &[], &[], &full).unwrap();
    let short = Policy {
        writable: &grant,
        ..full
    };
    assert!(matches!(
        image.verify(entry(), &[], &[], &short),
        Err(ImageError::Memory(Violation::Operand {
            reason: Reason::Outside { .. },
            ..
        }))
    ));
}

#[test]
fn storage_checks_cover_split_windows_and_unreachable_code() {
    let code = [
        (PC, decode::<I386Code32>(&STORE)),
        (CodeLocation::new(CS, 0x180), decode::<I386Code32>(&[0x90])),
    ];
    let image = Image::<I386Code32>::new(&code)
        .prepare_i386(snapshot())
        .unwrap();
    let policy = Policy {
        writable: &[span(DATA, 4)],
        ..Default::default()
    };
    let windows = [
        StorageWindow {
            logical: span(START, 0x81),
            space: 3,
            offset: 0,
        },
        StorageWindow {
            logical: span(DATA, 3),
            space: 3,
            offset: 0x100,
        },
        StorageWindow {
            logical: span(DATA + 3, 1),
            space: 3,
            offset: 0x80,
        },
    ];
    image.verify(entry(), &[], &[], &policy).unwrap();
    let run = |views: &[StorageWindow]| {
        image
            .map_storage(views, &policy)
            .unwrap()
            .verify(entry(), &[], &[])
    };
    assert!(matches!(
        run(&windows),
        Err(MappedError::Alias {
            address: 0x8043,
            alias: 0x4180,
            target: StorageTarget::Image(ImagePart::Instruction(1)),
            ..
        })
    ));
    assert!(matches!(
        run(&windows[..2]),
        Err(MappedError::Unmapped {
            address: 0x8043,
            ..
        })
    ));
    let mut disjoint = windows;
    disjoint[2].offset += 1;
    run(&disjoint).unwrap();
    let installed = [0xa3, 0x40, 0, 0, 0, 0x90];
    let offset = |linear| match linear {
        0x4100..=0x4104 => Some((linear - START) as usize),
        0x4180 => Some(5),
        _ => None,
    };
    image.check_output(&installed, offset).unwrap();
    // A linear snapshot uses CS.base + EIP. Preserve the gap between
    // the two instructions, even though the compact file above omits it.
    let mut linear = [0xcc; 0x81];
    linear[..5].copy_from_slice(&installed[..5]);
    linear[0x80] = 0x90;
    image.check_linear_output(&linear, START).unwrap();
    assert!(matches!(
        image.check_linear_output(&linear[..0x80], START),
        Err(OutputError::Outside {
            address: 0x4180,
            offset: 0x80,
            ..
        })
    ));
    let mut wrong = installed;
    wrong[5] ^= 1;
    assert!(matches!(
        image.check_output(&wrong, offset),
        Err(OutputError::Mismatch {
            part: ImagePart::Instruction(1),
            address: 0x4180,
            ..
        })
    ));
}

#[test]
fn every_fetch_must_fit_the_declared_cs_and_code_profile() {
    let last = CodeLocation::new(CS, 0xfffd);
    let code = [(last, decode::<I386Code16>(&[0xa3, 0x40, 0]))];
    let mut segments = snapshot();
    segments.cs = Segment {
        base: 0xffff0000,
        limit: u32::MAX,
    };
    Image::<I386Code16>::new(&code)
        .prepare_i386(segments)
        .unwrap();
    for (pc, base, limit) in [
        (CodeLocation::new(CS, 0xfffe), 0, u32::MAX),
        (CodeLocation::new(CS + 8, 0xfffd), 0, u32::MAX),
        (last, 0, 0xfffe),
        (last, 0xffff0001, u32::MAX),
    ] {
        segments.cs = Segment { base, limit };
        let bad = [(PC, decode::<I386Code16>(&[0x90])), (pc, code[0].1.clone())];
        assert!(matches!(
            Image::<I386Code16>::new(&bad).prepare_i386(segments),
            Err(ImageError::Analysis(AnalysisError::Encoding(1)))
        ));
    }
}

#[test]
fn fixed_windows_refuse_descriptor_changes_in_detached_code() {
    let code = [
        (PC, decode::<I386Code32>(&STORE)),
        (
            CodeLocation::new(CS, 0x180),
            decode::<I386Code32>(&[0x8e, 0xd8]),
        ),
    ];
    let view = Image::<I386Code32>::new(&code)
        .prepare_i386(snapshot())
        .unwrap();
    let policy = Policy {
        writable: &[span(DATA, 4)],
        ..Default::default()
    };
    view.verify(entry(), &[], &[], &policy).unwrap();
    let windows = [StorageWindow {
        logical: ByteSpan::ALL,
        space: 0,
        offset: 0,
    }];
    assert!(matches!(
        view.map_storage(&windows, &policy),
        Err(StorageError::MappingChange(1))
    ));
}
