//! Intel 80386 PRM §§16.2, 16.4, CALL and Jcc. Exercise the actual edge
//! constructors independently of register, memory and reference collection.
//! The companion public codec harnesses verify source extent and byte count.
use super::{control_flow, relative_point, successor};
use crate::{
    AddressSize, AnalysisPoint, CodeLocation, CodeMode, Condition, Instruction, InterruptState,
    Operand, OperandSize, Operation, Prefix, PrefixSequence, RelativeDisplacement,
};
use typed_isa_core::{ControlAction, ControlTarget};

// Use a widened signed sum. Both IP and EIP wrap while CS remains fixed.
#[kani::proof]
fn near_offset() {
    let seg = kani::any();
    let end: u32 = kani::any();
    let delta: i32 = kani::any();
    let wide: bool = kani::any();
    let stack = if kani::any() {
        AddressSize::Bits16
    } else {
        AddressSize::Bits32
    };
    let at = AnalysisPoint::new(CodeLocation::new(seg, end), InterruptState::Enabled, stack);
    let size = if wide {
        OperandSize::Doubleword
    } else {
        OperandSize::Word
    };
    let modulus = if wide { 1i64 << 32 } else { 1i64 << 16 };
    let point = |x: i64| {
        AnalysisPoint::new(
            CodeLocation::new(seg, x.rem_euclid(modulus) as u32),
            InterruptState::Enabled,
            stack,
        )
    };
    assert_eq!(
        relative_point(at, size, delta),
        point(i64::from(end) + i64::from(delta))
    );
    assert_eq!(relative_point(at, size, 0), point(i64::from(end)));
}

fn edges(
    mode: CodeMode,
    operation: Operation,
    d: RelativeDisplacement,
    at: AnalysisPoint,
    len: usize,
) -> super::ControlFlow {
    let prefixes = PrefixSequence::new(vec![Prefix::OperandSizeOverride]).unwrap();
    let op = Instruction::new(mode, prefixes, operation, vec![Operand::Relative(d)]).unwrap();
    let end = successor(&op, at, len);
    control_flow(&op, at, end)
}

#[kani::proof]
#[kani::unwind(4)]
fn call32_from_code16() {
    let seg = kani::any();
    let pc: u16 = kani::any();
    kani::assume(pc <= u16::MAX - 5);
    let d: i32 = kani::any();
    let point = |off| {
        AnalysisPoint::new(
            CodeLocation::new(seg, off),
            InterruptState::Enabled,
            AddressSize::Bits16,
        )
    };
    let at = AnalysisPoint {
        interrupt_state: InterruptState::EnableAfterNextInstruction,
        ..point(pc.into())
    };
    let flow = edges(
        CodeMode::Code16,
        Operation::Call,
        RelativeDisplacement::Doubleword(d),
        at,
        6,
    );
    let ControlAction::LinkedTransfer {
        target: ControlTarget::Direct(t),
        return_site,
    } = flow.action
    else {
        panic!("expected direct CALL")
    };
    let base = i64::from(pc) + 6;
    assert_eq!(t, point((base + i64::from(d)) as u32));
    assert_eq!(return_site, point(base as u32));
    assert!(flow.fallthrough.is_none() && flow.delay_slot.is_none());
}

#[kani::proof]
#[kani::unwind(4)]
fn jne16_from_code32() {
    let seg = kani::any();
    let pc: u32 = kani::any();
    kani::assume(pc <= u32::MAX - 2);
    let d: i8 = kani::any();
    let point = |off| {
        AnalysisPoint::new(
            CodeLocation::new(seg, off),
            InterruptState::Enabled,
            AddressSize::Bits32,
        )
    };
    let at = AnalysisPoint {
        interrupt_state: InterruptState::EnableAfterNextInstruction,
        ..point(pc)
    };
    let flow = edges(
        CodeMode::Code32,
        Operation::ConditionalJump(Condition::NotEqual),
        RelativeDisplacement::Byte(d),
        at,
        3,
    );
    let ControlAction::Transfer {
        target: ControlTarget::Direct(t),
    } = flow.action
    else {
        panic!("expected direct JNE")
    };
    let base = i64::from(pc) + 3;
    assert_eq!(t, point(u32::from((base + i64::from(d)) as u16)));
    assert_eq!(flow.fallthrough, Some(point(base as u32)));
    assert!(flow.delay_slot.is_none());
}
