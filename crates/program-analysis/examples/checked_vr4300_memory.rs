// Big-endian SDL stores from the selected byte to the end of its
// doubleword. Keep the 64-bit placement until the image has checked it.
use program_analysis::{
    ByteSpan,
    memory::{Image, ImageError, Policy, Reason, Violation},
};
use vr4300::{
    AnalysisPoint, GeneralRegister, Location::GeneralRegister as G, StatusFr, Vr4300Fr0,
    decode_word,
};

fn main() {
    let pc = 0xffff_ffff_8000_1000;
    // LUI t0,0x8000 / SDL zero,3(t0)
    let code = [(pc, 0x3c08_8000), (pc + 4, 0xb100_0003)]
        .map(|(at, word)| (at, decode_word(word, at, StatusFr::Zero).unwrap()));
    let image = Image::<Vr4300Fr0>::new(&code).prepare().unwrap();
    image
        .check_output(&[0x3c, 0x08, 0x80, 0, 0xb1, 0, 0, 3], |address| {
            address.checked_sub(0x8000_1000).map(|n| n as usize)
        })
        .unwrap();

    let store = ByteSpan::new(0x8000_0003, 5).unwrap();
    let grant = Policy {
        writable: &[store],
        ..Policy::default()
    };
    let check = |policy: &Policy<'_>| {
        image.verify(
            AnalysisPoint::new(pc),
            &[G(GeneralRegister::T0)],
            &[],
            policy,
        )
    };
    let analysis = check(&grant).unwrap();
    assert_eq!(analysis.memory_operands(1).unwrap()[0].bytes, Ok(store));

    let protect_last = Policy {
        protected: &[ByteSpan::new(0x8000_0007, 1).unwrap()],
        ..grant
    };
    assert!(matches!(
        check(&protect_last),
        Err(ImageError::Memory(Violation::Operand {
            input: 1,
            reason: Reason::Protected {
                address: 0x8000_0007,
                ..
            },
            ..
        }))
    ));
}
