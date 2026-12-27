//! SH-4 manual 9.42 and LDS FPSCR. A taken delay slot receives the
//! incoming PR/SZ. Its ordinary successor determines the target format.
use super::*;
use crate::{Sh4Pr0Sz0, Sh4Pr0Sz1, Sh4Pr1Sz0, Sh4Pr1Sz1};

#[kani::proof]
fn slot_effects() {
    let formats = [
        Sh4Pr0Sz0::FPSCR,
        Sh4Pr0Sz1::FPSCR,
        Sh4Pr1Sz0::FPSCR,
        Sh4Pr1Sz1::FPSCR,
    ];
    let i = kani::any::<usize>() & 3;
    let at = AnalysisPoint::new(
        kani::any::<u32>() & !1,
        GeneralRegisterBank::Unknown,
        FloatBank::Primary,
        Some(formats[i]),
    );
    let branch = Instruction::Bts { disp: kani::any() };
    let point = control_flow(&branch, at).delay_slot.unwrap().point;
    assert_eq!(point.fpscr, at.fpscr);
    assert_eq!(point.location, at.location.wrapping_add(2));
    let next = |op| control_flow(&op, point).fallthrough.unwrap();
    assert_eq!(next(Instruction::Nop).fpscr, Some(formats[i]));
    if i < 2 {
        let changed = next(Instruction::Fschg);
        assert_eq!(changed.fpscr, Some(formats[1 - i]));
        assert_eq!(changed.float_bank, FloatBank::Primary);
        let bank = next(Instruction::Frchg);
        assert_eq!(bank.fpscr, Some(formats[i]));
        assert_eq!(bank.float_bank, FloatBank::Alternate);
    }
    let rm = Register::new(kani::any::<u8>() & 15).unwrap();
    assert!(next(Instruction::LdsFpscr { rm }).fpscr.is_none());
    assert!(next(Instruction::LdsLFpscr { rm }).fpscr.is_none());
}
