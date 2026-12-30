// A V810 word store clears bits 1 and 0 of the effective address.
// Check the resulting word against both the grant and the placed code.
use program_analysis::{
    ByteSpan,
    alignment::Error,
    memory::{Image, ImageError, ImagePart, Policy, Reason, Violation},
};
use v810::{Location::Register as Gpr, Register, V810, decode_halfwords};

fn main() {
    // MOVEA -1,r1,r2 / ST.W r0,2[r2]. The code starts at 1002h.
    let code = [(0x1002, 0xa041, 0xffff), (0x1006, 0xdc02, 2)].map(|(pc, first, second)| {
        (
            pc,
            decode_halfwords(first, Some(second))
                .unwrap()
                .into_instruction(),
        )
    });
    let image = Image::<V810>::new(&code).prepare().unwrap();
    let base = Gpr(Register::new(1).unwrap());
    let tracked = [base, Gpr(Register::new(2).unwrap())];
    let policy = Policy {
        writable: &[ByteSpan::new(0x0ffc, 8).unwrap()],
        ..Policy::default()
    };
    let check = |inputs: &[_]| image.verify(0x1002, &tracked, inputs, &policy);

    // 0FFEh - 1 + 2 = 0FFFh. The write covers 0FFCh..0FFFh.
    let safe = check(&[(base, 0x0ffe)]).unwrap();
    assert_eq!(
        safe.memory_operands(1).unwrap()[0].bytes,
        Ok(ByteSpan::new(0x0ffc, 4).unwrap())
    );

    // 1000h - 1 + 2 = 1001h. The last two bytes hit MOVEA.
    assert!(matches!(
        check(&[(base, 0x1000)]),
        Err(ImageError::Write {
            input: 1,
            part: ImagePart::Instruction(0),
            address: 0x1002,
            ..
        })
    ));
    assert!(matches!(
        check(&[]),
        Err(ImageError::Memory(Violation::Operand {
            input: 1,
            reason: Reason::Address(Error::Unresolved),
            ..
        }))
    ));
}
