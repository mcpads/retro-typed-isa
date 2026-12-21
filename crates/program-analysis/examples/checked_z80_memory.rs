//! A conditional CALL can write a return address across the top of
//! memory. Protect a reset instruction outside this entry's flow.
use program_analysis::{
    ByteSpan,
    memory::{Image, ImageError, ImagePart, Policy},
};
use z80::{Condition, Instruction as I, Location::StackPointer, Z80};

fn main() {
    let code = [(0, I::Nop), (0x4000, I::CallCond(Condition::Nz, 0x8000))];
    let policy = Policy {
        writable: &[
            ByteSpan::new(0xfffe, 2).unwrap(),
            ByteSpan::new(0, 1).unwrap(),
        ],
        ..Policy::default()
    };
    let image = Image::<Z80>::new(&code);
    let verify = |sp| image.verify(0x4000, &[StackPointer], &[(StackPointer, sp)], &policy);
    verify(0).unwrap();
    let err = verify(1).unwrap_err();
    assert!(matches!(
        err,
        ImageError::Write {
            input: 1,
            operand: 1,
            part: ImagePart::Instruction(0),
            address: 0,
        }
    ));
    println!("{err}");
}
