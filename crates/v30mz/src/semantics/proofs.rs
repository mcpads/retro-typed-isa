//! NEC V30MZ CALL rel16. Check the opcode gate and the semantic path
//! separately, using the shared native V-series instruction.
use super::{AnalysisPoint, VSeriesInstruction, analyze};
use typed_isa_core::{ControlAction, ControlTarget};
use v30::{CallTarget, CodeLocation, InterruptState};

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
    let op = VSeriesInstruction::Call {
        target: CallTarget::Rel16(d),
    };
    let end = i32::from(pc) + 3;
    let point =
        |n: i32| AnalysisPoint::new(CodeLocation { seg, off: n as u16 }, InterruptState::Enabled);
    let [lo, hi] = d.to_le_bytes();
    let bytes = v30::encode_bytes(&op).unwrap();
    assert_eq!(bytes.as_slice(), [0xe8, lo, hi]);
    assert!(crate::validate_v30mz_encoding(&bytes).is_ok());
    let Ok(ref output) = analyze(&op, &at) else {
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
