// A conditional CALL may still write four bytes to the stack.
use program_analysis::{
    ByteSpan,
    memory::{Image, ImageError, Policy, Reason, Violation},
};
use tlcs900h::{AnalysisPoint, ImplicitState::StackPointer, Location, Tlcs900H, decode_bytes};
use typed_isa_core::{AccessKind, AccessOccurrence};

fn main() {
    // CALL Z,(XIX) at 001000h. The callee and return path are external.
    let at = AnalysisPoint::new(0x1000);
    let call = decode_bytes(&[0xb4, 0xe6]).unwrap().into_instruction();
    let items = [(at.location, call)];
    let image = Image::<Tlcs900H>::new(&items).prepare().unwrap();
    let sp = Location::Implicit(StackPointer);
    let inputs = [(sp, 0x8100_0200)];
    let registers = [sp];
    // XSP - 4 is 810001FCh. A0..A23 select bytes 0001FCh..0001FFh.
    let frame = ByteSpan::new(0x1fc, 4).unwrap();
    let policy = Policy {
        writable: &[frame],
        ..Policy::default()
    };
    let checked = image.verify(at, &registers, &inputs, &policy).unwrap();
    let operands = checked.memory_operands(0).unwrap();
    assert_eq!(operands.len(), 1);
    let write = &operands[0];
    assert_eq!(write.source.kind, AccessKind::Write);
    assert_eq!(write.source.occurrence, AccessOccurrence::Conditional);
    assert_eq!(write.bytes, Ok(frame));

    // Both branch outcomes are possible. Protect just the last stack byte.
    let denied = Policy {
        protected: &[ByteSpan::new(0x1ff, 1).unwrap()],
        ..policy
    };
    assert!(matches!(
        image.verify(at, &registers, &inputs, &denied),
        Err(ImageError::Memory(Violation::Operand {
            input: 0,
            kind: AccessKind::Write,
            reason: Reason::Protected { address: 0x1ff, .. },
            ..
        }))
    ));
}
