//! Check a stack save and a store through a little-endian image pointer.
//! All mappings and entry assumptions here are supplied by the caller.
use program_analysis::{
    ByteSpan,
    memory::{Image, ImageError, ImagePart, ImageRegion, Policy},
};
use sh4::{
    AnalysisPoint, FloatBank, GeneralRegisterBank, Instruction as I, Location, Register as R,
    Sh4Pr0Sz0 as Cpu,
};

fn main() {
    let at =
        AnalysisPoint::for_profile::<Cpu>(0x8000, GeneralRegisterBank::Primary, FloatBank::Primary);
    let reg = |r| Location::General(at.general_register(r));
    let code = [
        (0x8000, I::MovLPcRel { disp: 3, rn: R::R1 }), // pointer at 0x8010
        (
            0x8002,
            I::MovLStorePreDec {
                rm: R::R3,
                rn: R::R15,
            },
        ),
        (
            0x8004,
            I::MovLStore {
                rm: R::R3,
                rn: R::R1,
            },
        ),
    ];
    let buffer = ByteSpan::new(0x8020, 4).unwrap();
    let section = ByteSpan::new(0x8000, 0x100).unwrap();
    let policy = Policy {
        readable: &[ByteSpan::new(0x8010, 4).unwrap()],
        writable: &[section, ByteSpan::new(0x1ffc, 4).unwrap()],
        protected: &[],
    };
    let verify = |pointer: u32| {
        Image::<Cpu>::new(&code)
            .with_literals(&[(0x8010, pointer.to_le_bytes())])
            .with_regions(&[ImageRegion {
                bytes: section,
                exceptions: &[buffer],
            }])
            .verify(
                at,
                &[reg(R::R1), reg(R::R15)],
                &[(reg(R::R15), 0x2000)],
                &policy,
            )
    };
    let facts = verify(buffer.first()).unwrap();
    assert_eq!(facts.memory_operands(2).unwrap()[0].bytes, Ok(buffer));
    for (pointer, expected) in [
        (0x8004, ImagePart::Instruction(2)),
        (0x8010, ImagePart::Literal(0x8010)),
        (0x8024, ImagePart::Region(0)),
    ] {
        let err = verify(pointer).unwrap_err();
        assert!(matches!(
            err,
            ImageError::Write { input: 2, part, address, .. }
                if part == expected && address == pointer
        ));
        println!("{err}");
    }
}
