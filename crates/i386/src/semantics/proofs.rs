//! Intel 80386 PRM §§16.2, 16.4, CALL and Jcc. Exercise the actual edge
//! constructors independently of register, memory and reference collection.
//! The companion public codec harnesses verify source extent and byte count.
use super::{call_edges, control_flow, relative_point, successor};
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

fn overridden(mode: CodeMode, op: Operation, d: RelativeDisplacement) -> Instruction {
    let prefixes = PrefixSequence::new(vec![Prefix::OperandSizeOverride]).unwrap();
    Instruction::new(mode, prefixes, op, vec![Operand::Relative(d)]).unwrap()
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
    let op = overridden(
        CodeMode::Code16,
        Operation::Call,
        RelativeDisplacement::Doubleword(d),
    );
    let end = successor(&op, at, 6);
    let base = i64::from(pc) + 6;
    assert_eq!(end, point(base as u32));
    let (ControlTarget::Direct(target), return_site) = call_edges(&op, end) else {
        panic!("expected direct CALL")
    };
    assert_eq!(target, point((base + i64::from(d)) as u32));
    assert_eq!(return_site, point(base as u32));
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
    let op = overridden(
        CodeMode::Code32,
        Operation::ConditionalJump(Condition::NotEqual),
        RelativeDisplacement::Byte(d),
    );
    let flow = control_flow(&op, at, successor(&op, at, 3));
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

// Intel Jcc. Pack the decision for all 32 assignments of PF,SF,ZF,CF,OF.
// A flag is necessary exactly when some pair differing only there disagrees.
#[kani::proof]
#[kani::unwind(6)]
fn condition_inputs() {
    use crate::{Flag, Location};
    use Condition::*;
    use typed_isa_core::{AccessKind, AccessOccurrence};
    const O: u32 = 0xaaaa_aaaa;
    const C: u32 = 0xcccc_cccc;
    const Z: u32 = 0xf0f0_f0f0;
    const S: u32 = 0xff00_ff00;
    const P: u32 = 0xffff_0000;
    // Inspect one symbolic flag at a time. Its set mask also
    // selects the upper member of each compared truth-table pair.
    let (selected, distance, set) = [
        (Flag::Overflow, 1, O),
        (Flag::Carry, 2, C),
        (Flag::Zero, 4, Z),
        (Flag::Sign, 8, S),
        (Flag::Parity, 16, P),
    ][usize::from(kani::any::<u8>() % 5)];
    let check = |cc, truth: u32| {
        let needed = (truth ^ (truth >> distance)) & !set != 0;
        let mut inputs = Vec::with_capacity(3);
        super::read_condition(&mut inputs, cc, AccessOccurrence::Always);
        let mut present = false;
        for a in &inputs {
            assert_eq!(a.kind, AccessKind::Read);
            assert_eq!(a.occurrence, AccessOccurrence::Always);
            let Location::Flag(f) = a.location else {
                panic!("expected condition flag")
            };
            assert!(matches!(
                f,
                Flag::Overflow | Flag::Carry | Flag::Zero | Flag::Sign | Flag::Parity
            ));
            present |= f == selected;
        }
        assert_eq!(present, needed);
    };
    // Keep the flag slice concrete at each invocation.
    check(Overflow, O);
    check(NotOverflow, !O);
    check(Below, C);
    check(NotBelow, !C);
    check(Equal, Z);
    check(NotEqual, !Z);
    check(BelowOrEqual, C | Z);
    check(Above, !C & !Z);
    check(Sign, S);
    check(NotSign, !S);
    check(Parity, P);
    check(NotParity, !P);
    check(Less, S ^ O);
    check(GreaterOrEqual, !(S ^ O));
    check(LessOrEqual, Z | (S ^ O));
    check(Greater, !Z & !(S ^ O));
}
