//! ARM DDI 0100I, A4.1.10 and A7.1.19 BX. Distinguish the explicit operand
//! resolution API from the direct PC form checked at assembly.
use super::*;

fn mode() -> ProcessorMode {
    use ProcessorMode::*;
    [
        User, System, Fiq, Irq, Supervisor, Abort, Undefined, Unknown,
    ][kani::any::<usize>() & 7]
}

#[kani::proof]
fn exchange_operand() {
    let input = if kani::any() {
        AnalysisPoint::thumb(0, mode())
    } else {
        AnalysisPoint::arm(0, mode())
    };
    let value: u32 = kani::any();
    let address: u32 = kani::any();
    let load = input.armv4t_ldr_pc_target(address, value);
    // DDI 0100I A4-45, Use of R15. Check the memory address separately.
    let valid = input.state == ExecutionState::Arm && address % 4 == 0 && value % 4 != 2;
    assert_eq!(
        load,
        valid.then_some(AnalysisPoint::arm(value - value % 4, input.mode))
    );
    let dest = input.exchange_target(value);
    if value % 2 == 1 {
        assert_eq!(dest, Some(AnalysisPoint::thumb(value - 1, input.mode)));
    } else if value % 4 == 0 {
        assert_eq!(dest, Some(AnalysisPoint::arm(value, input.mode)));
    } else {
        assert_eq!(dest, None);
    }
}

#[kani::proof]
fn exchange_pc() {
    let pc = kani::any::<u32>() & !3;
    let m = mode();
    let arm = ArmInstruction::BranchExchange {
        condition: Condition::Always,
        target: Register::PC,
    };
    let thumb = ThumbInstruction::BranchExchange {
        source: Register::PC,
    };
    let a = arm_control_flow(&arm, AnalysisPoint::arm(pc, m)).unwrap();
    let t = thumb_control_flow(&thumb, AnalysisPoint::thumb(pc, m)).unwrap();
    let expected = |bias: u64| ControlAction::Transfer {
        target: ControlTarget::Direct(AnalysisPoint::arm((u64::from(pc) + bias) as u32, m)),
    };
    assert_eq!(a.action, expected(8));
    assert_eq!(t.action, expected(4));
    assert!(a.fallthrough.is_none() && t.fallthrough.is_none());
}
