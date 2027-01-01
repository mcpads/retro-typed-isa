//! DDI 0100I A4.1.7 and Thumb BKPT. No writes to the abort frame
//! on debug override. Otherwise the frame is independent of the comment.
use super::*;

#[kani::proof]
#[kani::unwind(6)]
fn arm_breakpoint() {
    let op = ArmInstruction::Breakpoint {
        comment: kani::any(),
    };
    let pc = kani::any::<u32>() & !3;
    let mut accesses = Vec::with_capacity(4);
    arm_extension_accesses(
        &op,
        AnalysisPoint::arm(pc, ProcessorMode::Irq),
        &mut accesses,
        &mut Vec::new(),
    );
    check_frame(&accesses);
}

#[kani::proof]
#[kani::unwind(6)]
fn thumb_breakpoint() {
    let op = ThumbInstruction::Breakpoint {
        comment: kani::any(),
    };
    let pc = kani::any::<u32>() & !1;
    let mut accesses = Vec::with_capacity(4);
    thumb_extension_accesses(
        &op,
        AnalysisPoint::thumb(pc, ProcessorMode::Fiq),
        &mut accesses,
    );
    check_frame(&accesses);
}

fn check_frame(accesses: &[LocationAccess<Location>]) {
    use AccessKind as K;
    let mut seen = 0u8;
    for a in accesses {
        assert_eq!(a.occurrence, AccessOccurrence::Conditional);
        seen |= match (a.kind, a.location) {
            (K::Read, Location::Status(StatusLocation::Current)) => 1,
            (K::Write, Location::Status(StatusLocation::Current)) => 2,
            (K::Write, Location::Status(StatusLocation::Saved(ProcessorMode::Abort))) => 4,
            (
                K::Write,
                Location::Register(RegisterLocation::Banked {
                    register: Register::LINK,
                    bank: RegisterBank::Abort,
                }),
            ) => 8,
            _ => panic!("unexpected BKPT effect"),
        };
    }
    assert_eq!(seen, 15);
}
