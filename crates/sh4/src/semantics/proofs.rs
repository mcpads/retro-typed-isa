//! SH-4 T branches after profile validation. The public byte comparison
//! exercises validation independently for each PR/SZ combination.
use super::*;
use crate::{Sh4Pr0Sz0, Sh4Pr0Sz1, Sh4Pr1Sz0, Sh4Pr1Sz1};

#[kani::proof]
#[kani::unwind(5)]
fn t_branch() {
    use FloatBank as F;
    use GeneralRegisterBank as G;
    let pc = kani::any::<u32>() & !1;
    let disp: i8 = kani::any();
    let fpscr = [
        Sh4Pr0Sz0::FPSCR,
        Sh4Pr0Sz1::FPSCR,
        Sh4Pr1Sz0::FPSCR,
        Sh4Pr1Sz1::FPSCR,
    ][kani::any::<usize>() & 3];
    let general = [G::Primary, G::Banked, G::Unknown][usize::from(kani::any::<u8>() % 3)];
    let float = [F::Primary, F::Alternate, F::Unknown][usize::from(kani::any::<u8>() % 3)];
    let at = AnalysisPoint::new(pc, general, float, Some(fpscr));
    // Keep the opcode fixed for each access and flow calculation.
    check(at, disp, Instruction::Bt { disp }, false);
    check(at, disp, Instruction::Bf { disp }, false);
    check(at, disp, Instruction::Bts { disp }, true);
    check(at, disp, Instruction::Bfs { disp }, true);
}

fn check(at: AnalysisPoint, disp: i8, op: Instruction, delayed: bool) {
    let pc = at.location;
    let mut accesses = Vec::with_capacity(1);
    add_instruction_accesses(&op, at, &mut accesses, &mut Vec::new());
    assert!(!accesses.is_empty());
    for a in &accesses {
        assert_eq!(a.location, Location::SrField(SrField::T));
        assert_eq!(a.kind, AccessKind::Read);
        assert_eq!(a.occurrence, AccessOccurrence::Always);
    }

    // Both /S paths execute the slot. Its unknown instruction can
    // change FPSCR, including FR. The slot itself sees the input state.
    let post = |location| {
        if delayed {
            AnalysisPoint::new(location, at.general_bank, FloatBank::Unknown, None)
        } else {
            AnalysisPoint { location, ..at }
        }
    };
    let dest = (i64::from(pc) + 4 + 2 * i64::from(disp)) as u32;
    let next = (u64::from(pc) + if delayed { 4 } else { 2 }) as u32;
    let flow = control_flow(&op, at);
    assert_eq!(
        flow.action,
        ControlAction::Transfer {
            target: ControlTarget::Direct(post(dest))
        }
    );
    assert_eq!(flow.fallthrough, Some(post(next)));
    assert_eq!(
        flow.delay_slot,
        delayed.then_some(DelaySlot {
            point: AnalysisPoint {
                location: (u64::from(pc) + 2) as u32,
                ..at
            },
            execution: DelaySlotExecution::Always,
        })
    );
}
