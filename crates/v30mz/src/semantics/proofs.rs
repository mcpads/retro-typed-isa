//! NEC V30MZ CALL rel16 and Jcc rel8. Prove the constructor's exact result, then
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

#[kani::proof]
#[kani::unwind(8)]
fn validate_jle() {
    let cond = v30::Condition::Le;
    let target: i8 = kani::any();
    let op = VSeriesInstruction::Jcc { cond, target };
    let Ok(ref checked) = Instruction::new(op) else {
        panic!("expected a valid V30MZ JLE")
    };
    let VSeriesInstruction::Jcc {
        cond: actual,
        target: d,
    } = &checked.0
    else {
        panic!("expected a short Jcc")
    };
    assert_eq!(*actual, cond);
    assert_eq!(*d, target);
}

// All 16 primary opcodes are valid on MZ. This checks the profile
// filter independently of the shared encoder.
#[kani::proof]
#[kani::unwind(4)]
fn jcc_primary() {
    let cc = kani::any::<u8>() & 15;
    assert!(crate::validate_v30mz_encoding(&[0x70 | cc, kani::any()]).is_ok());
}

// The constructor check includes 7Eh and the entire byte field.
#[kani::proof]
#[kani::unwind(7)]
fn jle_relative() {
    use typed_isa_core::{AccessKind, AccessOccurrence};
    use v30::{Condition, Flag, Location};
    let seg = kani::any();
    let pc: u16 = kani::any();
    let d: i8 = kani::any();
    let at = AnalysisPoint::new(
        CodeLocation { seg, off: pc },
        InterruptState::EnableAfterNextInstruction,
    );
    let op = Instruction(VSeriesInstruction::Jcc {
        cond: Condition::Le,
        target: d,
    });
    let facts = V30Mz::semantics(&op, &at).unwrap();
    let mut flags = 0;
    for a in &facts.location_accesses {
        assert_eq!(a.kind, AccessKind::Read);
        assert_eq!(a.occurrence, AccessOccurrence::Always);
        flags |= match a.location {
            Location::Flag(Flag::Zero) => 1,
            Location::Flag(Flag::Sign) => 2,
            Location::Flag(Flag::Overflow) => 4,
            _ => panic!("unexpected JLE input"),
        };
    }
    assert_eq!(flags, 7);
    let point =
        |n: i32| AnalysisPoint::new(CodeLocation { seg, off: n as u16 }, InterruptState::Enabled);
    let end = i32::from(pc) + 2;
    let flow = facts.control_flow;
    assert_eq!(
        flow.action,
        ControlAction::Transfer {
            target: ControlTarget::Direct(point(end + i32::from(d)))
        }
    );
    assert_eq!(flow.fallthrough, Some(point(end)));
    assert!(flow.delay_slot.is_none());
}
