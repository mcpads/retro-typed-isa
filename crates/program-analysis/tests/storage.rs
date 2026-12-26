//! The fixture declares each storage translation independently of ARM.
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiArm as Cpu, Location, ProcessorMode, Register, decode_arm_bytes,
};
use program_analysis::{
    ByteSpan, bounds,
    memory::{
        Image, ImageError, ImagePart, ImageRegion, MappedError, Policy, Reason, StorageError,
        StorageTarget, StorageWindow, Violation,
    },
};

const AT: AnalysisPoint = AnalysisPoint::arm(0x100, ProcessorMode::Irq);
const ALL: Policy<'static> = Policy {
    readable: &[ByteSpan::ALL],
    writable: &[ByteSpan::ALL],
    protected: &[],
};
fn r1() -> Location {
    Location::Register(AT.register_location(Register::new(1).unwrap()))
}
fn code() -> [(u32, arm7tdmi::ArmInstruction); 1] {
    [(
        0x100,
        decode_arm_bytes(&0x1581_0000u32.to_le_bytes()).unwrap(),
    )] // STRNE R0,[R1]
}
fn span(address: u32, width: u32) -> ByteSpan {
    ByteSpan::new(address, width).unwrap()
}
fn window(address: u32, width: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: span(address, width),
        space: 0,
        offset,
    }
}

#[test]
fn validate_every_fixed_byte_including_unused_words() {
    let code = code();
    let words = [(0x120, [0; 4])];
    let image = Image::<Cpu>::new(&code)
        .with_literals(&words)
        .prepare()
        .unwrap();
    let fixed = window(0x100, 4, 0);
    let invalid = |windows: &[StorageWindow]| image.map_storage(windows, &ALL).unwrap_err();
    assert_eq!(invalid(&[fixed]), StorageError::Unmapped(0x120));
    assert_eq!(
        invalid(&[fixed, window(0x120, 4, u32::MAX - 2)]),
        StorageError::Overflow(1)
    );
    assert!(matches!(
        invalid(&[fixed, window(0x103, 32, 0)]),
        StorageError::Windows(bounds::Error::Overlap { address: 0x103, .. })
    ));
    assert_eq!(
        invalid(&[fixed, window(0x120, 4, 3)]),
        StorageError::Overlap {
            first: 0x103,
            second: 0x120
        }
    );
    // Even two parts of the same instruction need distinct bytes.
    assert_eq!(
        invalid(&[
            window(0x100, 3, 0),
            window(0x103, 1, 1),
            window(0x120, 4, 8)
        ]),
        StorageError::Overlap {
            first: 0x101,
            second: 0x103
        }
    );
    let windows = [fixed, window(0x120, 4, u32::MAX - 3)];
    image.map_storage(&windows, &ALL).unwrap();
    let policy = Policy {
        protected: &[span(0x123, 2)],
        ..ALL
    };
    assert!(matches!(
        image.map_storage(&windows, &policy),
        Err(StorageError::Unmapped(0x124))
    ));
}

#[test]
fn a_conditional_store_crosses_windows_as_one_logical_operand() {
    let code = code();
    let words = [(0x120, [0; 4])];
    let image = Image::<Cpu>::new(&code)
        .with_literals(&words)
        .prepare()
        .unwrap();
    let mut windows = [
        window(0x100, 4, 0),
        window(0x120, 4, 8),
        window(0x200, 3, 20),
        window(0x203, 1, 11),
    ];
    let inputs = [(r1(), 0x200)];
    let mapped = image.map_storage(&windows, &ALL).unwrap();
    assert!(matches!(
        mapped.verify(AT, &[r1()], &inputs),
        Err(MappedError::Alias {
            input: 0,
            operand: 0,
            address: 0x203,
            alias: 0x123,
            target: StorageTarget::Image(ImagePart::Literal(0x120)),
        })
    ));
    let partial = image.map_storage(&windows[..3], &ALL).unwrap();
    assert!(matches!(
        partial.verify(AT, &[r1()], &inputs),
        Err(MappedError::Unmapped {
            input: 0,
            operand: 0,
            address: 0x203
        })
    ));
    windows[3].space = 1;
    let separate = image.map_storage(&windows, &ALL).unwrap();
    separate.verify(AT, &[r1()], &inputs).unwrap();
    assert!(matches!(
        separate.verify(AT, &[r1()], &[]),
        Err(MappedError::Image(ImageError::Memory(Violation::Operand {
            reason: Reason::Address(_),
            ..
        })))
    ));
    let policy = Policy {
        writable: &[span(0x200, 3), span(0x203, 1)],
        ..ALL
    };
    let denied = image.map_storage(&windows, &policy).unwrap();
    assert!(matches!(
        denied.verify(AT, &[r1()], &inputs),
        Err(MappedError::Image(ImageError::Memory(Violation::Operand {
            reason: Reason::Outside { .. },
            ..
        })))
    ));
}

#[test]
fn an_exception_does_not_open_another_view_of_the_same_bytes() {
    let code = code();
    let regions = [ImageRegion {
        bytes: span(0x200, 16),
        exceptions: &[span(0x204, 4)],
    }];
    let image = Image::<Cpu>::new(&code)
        .with_regions(&regions)
        .prepare()
        .unwrap();
    let mut windows = [
        window(0x100, 4, 5),
        window(0x200, 16, 0),
        window(0x300, 16, 0),
    ];
    assert!(matches!(
        image.map_storage(&windows, &ALL),
        Err(StorageError::Exception {
            region: 0,
            exception: 0,
            address: 0x100
        })
    ));
    windows[0].space = 1;
    let mapped = image.map_storage(&windows, &ALL).unwrap();
    let verify = |v| mapped.verify(AT, &[r1()], &[(r1(), v)]);
    verify(0x204).unwrap();
    assert!(matches!(
        verify(0x304),
        Err(MappedError::Alias {
            address: 0x304,
            alias: 0x204,
            target: StorageTarget::Image(ImagePart::Region(0)),
            ..
        })
    ));
    assert!(matches!(
        verify(0x208),
        Err(MappedError::Image(ImageError::Write {
            part: ImagePart::Region(0),
            ..
        }))
    ));
}

#[test]
fn the_full_space_and_last_byte_do_not_require_per_byte_expansion() {
    let code = code();
    let end = u32::MAX - 3;
    let regions = [ImageRegion {
        bytes: ByteSpan::ALL,
        exceptions: &[span(end, 4)],
    }];
    let image = Image::<Cpu>::new(&code)
        .with_regions(&regions)
        .prepare()
        .unwrap();
    let identity = StorageWindow {
        logical: ByteSpan::ALL,
        space: 0,
        offset: 0,
    };
    let mapped = image.map_storage(&[identity], &ALL).unwrap();
    mapped.verify(AT, &[r1()], &[(r1(), end)]).unwrap();
}

#[test]
fn every_initial_assignment_is_checked_against_the_same_protections() {
    use program_analysis::memory::{EntryErrors, ImageEntry};
    let code = code();
    let image = Image::<Cpu>::new(&code).prepare().unwrap();
    let windows = [window(0x100, 4, 0), window(0x200, 8, 0)];
    let mapped = image.map_storage(&windows, &ALL).unwrap();
    let tracked = [r1()];
    let assignments = [0x204, 0x200, 0x100, 0x208].map(|address| [(r1(), address)]);
    let cases = assignments.each_ref().map(|inputs| ImageEntry {
        point: AT,
        locations: &tracked,
        inputs,
    });
    mapped.verify_entries(&cases[..1]).unwrap();
    let EntryErrors::Failed(failures) = mapped.verify_entries(&cases).unwrap_err() else {
        panic!("expected failures from the other bindings");
    };
    assert!(matches!(
        failures.as_slice(),
        [
            (
                1,
                MappedError::Alias {
                    address: 0x200,
                    alias: 0x100,
                    ..
                }
            ),
            (
                2,
                MappedError::Image(ImageError::Write { address: 0x100, .. })
            ),
            (3, MappedError::Unmapped { address: 0x208, .. })
        ]
    ));
}
