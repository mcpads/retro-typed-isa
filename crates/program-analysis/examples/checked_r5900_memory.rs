// Track both physical words to establish ADDIU's signed-word input.
// The SQ instruction itself needs only the low word for its address.
use program_analysis::{
    ByteSpan,
    alignment::Error,
    memory::{Image, ImageError, Policy, Reason, Violation},
};
use r5900::{AnalysisPoint, GeneralRegister, GeneralStorage, Location, R5900, decode_word};

fn main() {
    let words = [
        0x3c04_0001, // LUI   a0,0x0001
        0x3484_1ff0, // ORI   a0,a0,0x1ff0
        0x2484_0020, // ADDIU a0,a0,32
        0x7c88_000f, // SQ    t0,15(a0)
    ];
    let code: Vec<_> = words
        .iter()
        .enumerate()
        .map(|(i, word)| {
            let pc = 0x0010_0000 + 4 * i as u32;
            (pc, decode_word(*word, pc).unwrap())
        })
        .collect();
    let entry = AnalysisPoint::new(code[0].0);
    let regs = [0, 4].map(|byte_offset| {
        Location::General(GeneralStorage {
            register: GeneralRegister::A0,
            byte_offset,
            byte_len: 4,
        })
    });
    let image = Image::<R5900>::new(&code).prepare().unwrap();
    // SQ clears the low four bits of the sum 0x1201f.
    let bytes = ByteSpan::new(0x12010, 16).unwrap();
    let policy = Policy {
        writable: &[bytes],
        ..Policy::default()
    };
    let analysis = image.verify(entry, &regs, &[], &policy).unwrap();
    assert_eq!(analysis.memory_operands(3).unwrap()[0].bytes, Ok(bytes));

    // Dropping the high word loses the WordValue proof before ADDIU.
    assert!(matches!(
        image.verify(entry, &regs[..1], &[], &policy),
        Err(ImageError::Memory(Violation::Operand {
            input: 3,
            reason: Reason::Address(Error::Unresolved),
            ..
        }))
    ));
}
