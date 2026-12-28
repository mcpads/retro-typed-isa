//! Gekko Appendix A and 750CL A-1. DQ offsets have 12 bits. B and
//! BC use 24 and 14 bits in units of words, with AA selecting a fixed zero base.
use super::Mismatches;
use powerpc_gekko_750cl::{
    self as p, Instruction, InstructionForm::*, InstructionModifiers, Operand as O,
    PowerPc750Cl as Cl, PowerPcGekko as Gekko,
};
use typed_isa_core::TypedIsa;

#[test]
fn paired_displacements() {
    let mut m = Mismatches::default();
    for d in i16::MIN..=i16::MAX {
        for form in [PsqL, PsqLu, PsqSt, PsqStu] {
            let i = Instruction::new(
                form,
                [
                    O::FloatingRegister(p::FloatingRegister::new(19).unwrap()),
                    O::SignedImmediate(d),
                    O::GeneralRegister(p::GeneralRegister::new(3).unwrap()),
                    O::PairedSingleWidth(p::PairedSingleWidth::Pair),
                    O::QuantizationRegister(p::QuantizationRegister::new(5).unwrap()),
                ],
            )
            .unwrap();
            let ok = (-2048..2048).contains(&d);
            m.probe::<Cl>(0, &i, ok);
            m.probe::<Gekko>(0, &i, ok);
        }
    }
    m.finish();
}

#[test]
fn absolute_and_relative_targets() {
    let mut m = Mismatches::default();
    for (form, span) in [(Bc, 32768u32), (B, 33554432)] {
        for absolute in [false, true] {
            for link in [false, true] {
                let flags = InstructionModifiers {
                    absolute,
                    link,
                    ..Default::default()
                };
                for base in [
                    0,
                    span - 4,
                    span,
                    0x8000_0000,
                    0u32.wrapping_sub(span),
                    0u32.wrapping_sub(span + 4),
                    u32::MAX - 3,
                ] {
                    for address in base..=base + 3 {
                        let target = O::BranchTarget(address);
                        let op = if form == B {
                            Instruction::with_modifiers(form, flags, [target])
                        } else {
                            Instruction::with_modifiers(
                                form,
                                flags,
                                [
                                    O::BranchOptions(p::BranchOptions::new(12).unwrap()),
                                    O::ConditionRegisterBit(
                                        p::ConditionRegisterBit::new(5).unwrap(),
                                    ),
                                    target,
                                ],
                            )
                        };
                        let i = op.unwrap();
                        let fits = (-(span as i32)..span as i32).contains(&(address as i32));
                        let ok = address % 4 == 0 && (!absolute || fits);
                        m.probe::<Cl>(base, &i, ok);
                        m.probe::<Gekko>(base, &i, ok);
                        assert_eq!(Cl::encode_one(&i, &0).is_ok(), ok && fits);
                        assert_eq!(Gekko::encode_one(&i, &0).is_ok(), ok && fits);
                    }
                }
            }
        }
    }
    m.finish();
}
