//! A MOVEP.L store can use four alternating bytes. Even when an interval
//! permits all eight bytes, the image protects the unselected lanes.
use m68000::{
    AddressRegister::A0, AddressSize, AnalysisPoint, CodeLocation, DataRegister::D0, Instruction,
    Location, Mc68000, MovePeripheralDirection, PrivilegeMode,
};
use program_analysis::{
    ByteSpan,
    memory::{Image, ImageError, ImagePart, ImageRegion, Policy},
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
}
