//! NEC V30MZ CALL rel16. Prove the constructor's exact result, then
//! use that representation as the input to the public semantic API.
use super::{AnalysisPoint, VSeriesInstruction};
use crate::{Instruction, V30Mz};
use typed_isa_core::{ControlAction, ControlTarget, StaticSemantics};
use v30::{CallTarget, CodeLocation, InterruptState};

#[kani::proof]
#[kani::unwind(8)]
fn validate_call() {
    let d: i16 = kani::any();
    let op = VSeriesInstruction::Call {
        target: CallTarget::Rel16(d),
    };
    let Ok(ref checked) = Instruction::new(op) else {
        panic!("expected a valid V30MZ CALL")
    };
    let VSeriesInstruction::Call {
        target: CallTarget::Rel16(actual),
    } = &checked.0
    else {
        panic!("expected a relative CALL")
    };
    assert_eq!(*actual, d);
}

#[kani::proof]
#[kani::unwind(8)]
fn call_relative() {
    let seg = kani::any();
    let pc: u16 = kani::any();
    let d: i16 = kani::any();
    let at = AnalysisPoint::new(
        CodeLocation { seg, off: pc },
        InterruptState::EnableAfterNextInstruction,
    );
    // validate_call proves this is precisely Instruction::new's output
    // for every d. Keep the two symbolic executions independent.
    let op = Instruction(VSeriesInstruction::Call {
        target: CallTarget::Rel16(d),
    });
    let end = i32::from(pc) + 3;
    let point =
        |n: i32| AnalysisPoint::new(CodeLocation { seg, off: n as u16 }, InterruptState::Enabled);
    let [lo, hi] = d.to_le_bytes();
    let bytes = v30::encode_bytes(op.as_v_series()).unwrap();
    assert_eq!(bytes.as_slice(), [0xe8, lo, hi]);
    assert!(crate::validate_v30mz_encoding(&bytes).is_ok());
    let Ok(ref output) = V30Mz::semantics(&op, &at) else {
        panic!("expected a valid near CALL")
    };
    let flow = &output.control_flow;
    let ControlAction::LinkedTransfer {
        target: ControlTarget::Direct(dest),
        return_site,
    } = flow.action
    else {
        panic!("expected a direct CALL")
    };
    assert_eq!(dest, point(end + i32::from(d)));
    assert_eq!(return_site, point(end));
    assert!(flow.fallthrough.is_none());
    assert!(flow.delay_slot.is_none());
}
