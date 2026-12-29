// Check every possible early stop of a scan before approving the following store.
use program_analysis::{
    ByteSpan,
    memory::{Image, ImageError, Policy, Reason, Violation},
};
use v30::{
    AnalysisPoint, CodeLocation, InterruptState,
    Location::{Register16, SegmentRegister},
    Register16 as W,
    SegmentRegister::{DS, ES},
    V30,
};

fn main() {
    // CLD / REPNE SCASB / JCXZ outside / MOV [DI],AL
    let entry = AnalysisPoint::new(
        CodeLocation {
            seg: 0x1000,
            off: 0,
        },
        InterruptState::Enabled,
    );
    let bytes = [0xfc, 0xf2, 0xae, 0xe3, 2, 0x88, 5];
    let code = v30::verify_placed_program(&bytes, entry.location)
        .unwrap()
        .into_iter()
        .map(|op| (op.location, op.instruction))
        .collect::<Vec<_>>();
    let image = Image::<V30>::new(&code).prepare().unwrap();
    let inputs = [
        (Register16(W::CX), 3),
        (Register16(W::DI), 0x20),
        (SegmentRegister(ES), 0x3000),
        (SegmentRegister(DS), 0x4000),
    ];
    let registers = inputs.each_ref().map(|(l, _)| l.clone());
    let policy = Policy {
        readable: &[ByteSpan::new(0x30020, 3).unwrap()],
        writable: &[ByteSpan::new(0x40021, 2).unwrap()],
        protected: &[],
    };
    // CLD sets DF before the scan, so its entry value is unrestricted.
    let checked = image
        .verify_strings(entry, &registers, &inputs, None, &policy)
        .unwrap();
    assert_eq!(checked.plans(1).unwrap()[0].lengths(), 1..=3);
    // Only the first two matches leave CX nonzero and reach DS:DI.
    assert_eq!(
        checked.values_before(3, &Register16(W::DI)),
        Some(vec![0x21, 0x22])
    );

    let denied = Policy {
        protected: &[ByteSpan::new(0x40022, 1).unwrap()],
        ..policy
    };
    assert!(matches!(
        image.verify_strings(entry, &registers, &inputs, None, &denied),
        Err(ImageError::Memory(Violation::Operand {
            input: 3,
            reason: Reason::Protected {
                address: 0x40022,
                ..
            },
            ..
        }))
    ));
}
