// A writable copy can still depend on its own earlier writes.
use program_analysis::{
    ByteSpan,
    memory::{Policy, Reason, strings::Repeat},
};
use v30::{
    AnalysisPoint, CodeLocation, Flag, InterruptState, Location as L, Register16 as W,
    SegmentRegister as S, decode_bytes,
};

fn main() {
    // REP MOVSW, forward, two words. ES and DS differ by a paragraph.
    let at = AnalysisPoint::new(
        CodeLocation {
            seg: 0x2000,
            off: 0,
        },
        InterruptState::Disabled,
    );
    let ins = decode_bytes(&[0xf3, 0xa5]).unwrap().instruction;
    let copy = Repeat::v30(&ins, &at, |l| match l {
        L::Register16(W::CX) => Some(2),
        L::Flag(Flag::Direction) => Some(0),
        L::SegmentRegister(S::DS) => Some(0x1000),
        L::Register16(W::SI) => Some(0x20),
        L::SegmentRegister(S::ES) => Some(0x1001),
        L::Register16(W::DI) => Some(0x13),
        _ => None,
    })
    .unwrap();
    let mut policy = Policy {
        readable: &[ByteSpan::new(0x10020, 4).unwrap()],
        writable: &[ByteSpan::new(0x10023, 4).unwrap()],
        protected: &[],
    };
    copy.verify_memory(&policy).unwrap();
    // The first write changes the high byte of the second source word.
    let alias = copy.first_dependency().unwrap();
    assert_eq!((alias.write.iteration, alias.read.iteration), (0, 1));
    assert_eq!(alias.address, 0x10023);
    let end = copy.exit(2).unwrap();
    assert_eq!((end.cx, end.si, end.di), (0, Some(0x24), Some(0x17)));

    // Deny the final byte. A check of the first iteration alone would pass.
    let protected = [ByteSpan::new(0x10026, 1).unwrap()];
    policy.protected = &protected;
    let failure = copy.verify_memory(&policy).unwrap_err();
    assert_eq!(failure.event.iteration, 1);
    assert_eq!(
        failure.reason,
        Reason::Protected {
            region: 0,
            address: 0x10026
        }
    );
}
