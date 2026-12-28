//! Sony VFPU User's Manual §2.6 and Instruction Manual pp. 11–14,
//! 58–73. Selectors 0..=5 are bits, 6 is a lane mode for VCMOV only.
//! Preserve the complete three-bit field in the wire representation.
use super::check;
use allegrex::{
    Allegrex, AnalysisPoint, Instruction, InstructionSemantics, Location, SemanticError,
    VectorRegister, VectorSize::*, VfpuConditionBit, VfpuForm, VfpuInstruction, VfpuOperands,
    VfpuOperation::*, VfpuPrefixState,
};
use typed_isa_core::{AccessKind, AccessOccurrence, DelaySlotExecution, StaticSemantics};

const PC: u32 = 0x0880_0000;
const POINT: AnalysisPoint = AnalysisPoint::new(PC, VfpuPrefixState::inactive());

#[track_caller]
fn predicate_bits(facts: &InstructionSemantics) -> u8 {
    let mut bits = 0;
    for a in &facts.location_accesses {
        match a.location {
            Location::VfpuCondition(k) => {
                assert_eq!(
                    (a.kind, a.occurrence),
                    (AccessKind::Read, AccessOccurrence::Always)
                );
                assert!(k.index() < 6);
                bits |= 1 << k.index();
            }
            Location::VfpuControl(allegrex::VfpuControlRegister::Condition) => {
                panic!("whole CC accessed")
            }
            _ => (),
        }
    }
    bits
}

#[test]
fn branch_bit_and_signed_offset() {
    for (base, op, likely) in [
        (0x4900_0000, BranchFalse, false),
        (0x4901_0000, BranchTrue, false),
        (0x4902_0000, BranchFalseLikely, true),
        (0x4903_0000, BranchTrueLikely, true),
    ] {
        let form = VfpuForm::new(op, None).unwrap();
        for selector in 0..8 {
            let condition = VfpuConditionBit::new(selector).unwrap();
            assert_eq!(condition.is_condition_bit(), selector < 6);
            for offset in i16::MIN..=i16::MAX {
                let target = (i64::from(PC) + 4 + 4 * i64::from(offset)) as u32;
                let raw = base | u32::from(selector) << 18 | u32::from(offset as u16);
                let i = Instruction::Vfpu(
                    VfpuInstruction::new(form, VfpuOperands::Branch { condition, target }).unwrap(),
                );
                let result = Allegrex::semantics(&i, &POINT);
                check::<Allegrex>(PC, &raw.to_le_bytes(), i);
                if selector >= 6 {
                    assert_eq!(
                        result,
                        Err(SemanticError::UnspecifiedBranchCondition { selector })
                    );
                } else {
                    let facts = result.unwrap();
                    assert_eq!(predicate_bits(&facts), 1 << selector);
                    let flow = facts.control_flow;
                    assert_eq!(flow.action.direct_transfer().unwrap().0.location, target);
                    let slot = flow.delay_slot.unwrap();
                    assert_eq!(slot.point, AnalysisPoint::new(PC + 4, POINT.prefixes));
                    assert_eq!(
                        slot.execution,
                        if likely {
                            DelaySlotExecution::WhenTransferOccurs
                        } else {
                            DelaySlotExecution::Always
                        }
                    );
                }
            }
        }
    }
}

#[test]
fn conditional_move_selector_and_both_registers() {
    for (base, op) in [
        (0xd2a0_0000, ConditionalMoveTrue),
        (0xd2a8_0000, ConditionalMoveFalse),
    ] {
        for (suffix, shape, mask) in [
            (0, Single, 1),
            (0x80, Pair, 3),
            (0x8000, Triple, 7),
            (0x8080, Quad, 15),
        ] {
            let form = VfpuForm::new(op, Some(shape)).unwrap();
            for selector in 0..8 {
                let condition = VfpuConditionBit::new(selector).unwrap();
                for vs in 0..128 {
                    let source = VectorRegister::new(vs).unwrap();
                    for vd in 0..128 {
                        let destination = VectorRegister::new(vd).unwrap();
                        let raw = base
                            | suffix
                            | u32::from(selector) << 16
                            | u32::from(vs) << 8
                            | u32::from(vd);
                        let args = VfpuOperands::ConditionalMove {
                            destination,
                            source,
                            condition,
                        };
                        let i = Instruction::Vfpu(VfpuInstruction::new(form, args).unwrap());
                        let result = Allegrex::semantics(&i, &POINT);
                        check::<Allegrex>(PC, &raw.to_le_bytes(), i);
                        match selector {
                            0..=5 => assert_eq!(predicate_bits(&result.unwrap()), 1 << selector),
                            6 => assert_eq!(predicate_bits(&result.unwrap()), mask),
                            _ => assert_eq!(result, Err(SemanticError::UnspecifiedMoveCondition)),
                        }
                    }
                }
            }
        }
    }
}
