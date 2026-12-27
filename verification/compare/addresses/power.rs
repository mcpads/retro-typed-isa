//! IBM Gekko Table 2-46 and 750CL Table 2-49. BO=12 tests a CR bit.
//! BO=20 ignores CR and CTR, even though the form is still BC.
use super::{Rows, bit_cases, placed, transfer};
use powerpc_gekko_750cl::{
    AnalysisPoint as At, BranchOptions, ConditionRegisterBit, Instruction, InstructionForm as F,
    InstructionModifiers, Operand as O, PowerPc750Cl, PowerPcGekko,
};

fn check(rows: &mut Rows, pc: u32, i: u32, options: Option<(u8, u8)>) {
    let (key, tag) = match options {
        None => ("ppc_b", 0x4800_0000),
        Some((12, 2)) => ("ppc_bc", 0x4182_0000),
        Some((20, 0)) => ("ppc_always", 0x4280_0000),
        _ => unreachable!(),
    };
    for absolute in [false, true] {
        for link in [false, true] {
            let c = rows.read(key, pc, i);
            let flags = (u32::from(absolute) << 1) | u32::from(link);
            assert_eq!(c.word, tag | i << 2 | flags);
            let dest = c.target.unwrap();
            let base = if absolute { 0 } else { pc };
            assert_eq!(dest, base.wrapping_add_signed(c.offset));
            let modifiers = InstructionModifiers {
                link,
                absolute,
                ..Default::default()
            };
            let target = O::BranchTarget(dest);
            let op = if let Some((bo, bi)) = options {
                Instruction::with_modifiers(
                    F::Bc,
                    modifiers,
                    [
                        O::BranchOptions(BranchOptions::new(bo).unwrap()),
                        O::ConditionRegisterBit(ConditionRegisterBit::new(bi).unwrap()),
                        target,
                    ],
                )
            } else {
                Instruction::with_modifiers(F::B, modifiers, [target])
            }
            .unwrap();
            let at = At::new(pc);
            let bytes = c.word.to_be_bytes();
            let a = placed::<PowerPcGekko>(&at, &bytes, op.clone());
            let b = placed::<PowerPc750Cl>(&at, &bytes, op);
            let next = At::new(pc.wrapping_add(4));
            for flow in [a.control_flow, b.control_flow] {
                transfer(
                    flow,
                    At::new(dest),
                    (options == Some((12, 2))).then_some(next),
                    link.then_some(next),
                    None,
                );
            }
        }
    }
}
pub fn compare(rows: &mut Rows) {
    for pc in [0, 0x8000_0000, 0xffff_fffc] {
        for i in bit_cases(24) {
            check(rows, pc, i, None);
        }
        for i in 0..16384 {
            check(rows, pc, i, Some((12, 2)));
        }
        for i in bit_cases(14) {
            check(rows, pc, i, Some((20, 0)));
        }
    }
}
