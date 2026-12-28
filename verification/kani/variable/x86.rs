//! The selector is independent of the offset. Use widened arithmetic for
//! the next offset, then project both edges onto IP.
use super::branch;
use typed_isa_core::StaticSemantics;
use v30::{AnalysisPoint, CallTarget, CodeLocation, Instruction, InterruptState, V30};

#[kani::proof]
#[kani::unwind(8)]
fn v30_call() {
    let seg = kani::any();
    let pc: u16 = kani::any();
    let d: i16 = kani::any();
    let at = AnalysisPoint::new(
        CodeLocation { seg, off: pc },
        InterruptState::EnableAfterNextInstruction,
    );
    let op = Instruction::Call {
        target: CallTarget::Rel16(d),
    };
    let result = V30::semantics(&op, &at);
    let end = i32::from(pc) + 3;
    let point =
        |n: i32| AnalysisPoint::new(CodeLocation { seg, off: n as u16 }, InterruptState::Enabled);
    branch(
        result.unwrap().control_flow,
        point(end + i32::from(d)),
        None,
        Some(point(end)),
    );
}

#[kani::proof]
fn nec_stack_regions() {
    use v30::{Location, MemoryLocation, OffsetAddress, SegmentRegister, SegmentSelection};
    let region = |(d, n)| {
        Location::Memory(MemoryLocation {
            segment: SegmentSelection::Register(SegmentRegister::SS),
            offset: if d == 0 {
                OffsetAddress::Stack
            } else {
                OffsetAddress::StackRelative(d)
            },
            byte_len: n,
        })
    };
    crate::stack_regions(false, |a, b| V30::storage_relation(&region(a), &region(b)));
}
