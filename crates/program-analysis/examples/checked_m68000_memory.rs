//! A MOVEP.L store can use four alternating bytes. Even when an interval
//! permits all eight bytes, the image protects the unselected lanes.
use m68000::{
    AddressRegister::A0, AddressSize, AnalysisPoint, CodeLocation, DataRegister::D0, Instruction,
    Location, Mc68000, MovePeripheralDirection, PrivilegeMode,
};
use program_analysis::{
    ByteSpan,
    memory::{Image, ImageError, ImagePart, ImageRegion, MappedError, Policy, StorageWindow},
};

fn main() {
    let at = AnalysisPoint::new(CodeLocation::new(0x1000), PrivilegeMode::Supervisor);
    let base = Location::AddressRegister(at.address_register(A0));
    let code = [(
        at.location,
        Instruction::MovePeripheral {
            size: AddressSize::Long,
            direction: MovePeripheralDirection::RegisterToMemory,
            data_register: D0,
            address_register: A0,
            displacement: 0,
        },
    )];
    let record = ByteSpan::new(0x2000, 8).unwrap();
    let lanes = [1, 3, 5, 7].map(|n| ByteSpan::new(record.first() + n, 1).unwrap());
    let policy = Policy {
        writable: &[record],
        ..Policy::default()
    };
    let regions = [ImageRegion {
        bytes: record,
        exceptions: &lanes,
    }];
    let image = Image::<Mc68000>::new(&code).with_regions(&regions);
    let verify = |addr| image.verify(at, &[base], &[(base, addr)], &policy);

    let facts = verify(0x2001).unwrap();
    for (operand, expected) in facts.memory_operands(0).unwrap().iter().zip(lanes) {
        assert_eq!(operand.bytes, Ok(expected));
    }
    let err = verify(0x2000).unwrap_err();
    assert!(matches!(
        err,
        ImageError::Write {
            part: ImagePart::Region(0),
            address: 0x2000,
            ..
        }
    ));
    println!("{err}");

    // Both logical windows view the same bytes in this fixed mapping.
    let windows = [0, 0x0100_0000].map(|start| StorageWindow {
        logical: ByteSpan::new(start, 0x0100_0000).unwrap(),
        space: 0,
        offset: CodeLocation::new(start).bus_address(),
    });
    let policy = Policy {
        writable: &[ByteSpan::new(0x0100_0000, 0x0100_0000).unwrap()],
        ..Policy::default()
    };
    let prepared = image.prepare().unwrap();
    let mapped = prepared.map_storage(&windows, &policy).unwrap();
    let incoming = &[(base, 0x0100_1000)];
    prepared.verify(at, &[base], incoming, &policy).unwrap();
    let err = mapped.verify(at, &[base], incoming).unwrap_err();
    assert!(matches!(
        err,
        MappedError::Alias {
            address: 0x0100_1000,
            alias: 0x1000,
            ..
        }
    ));
    println!("{err}");
}
