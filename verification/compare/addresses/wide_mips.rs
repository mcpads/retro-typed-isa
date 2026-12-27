//! NEC VR4300 and EE Core Instruction Set Manual, BEQ, BEQL, J and JAL.
use super::{Rows, bit_cases, placed, transfer};
use r5900::{
    AnalysisPoint as EeAt, GeneralRegister as G, Instruction as Ee, InstructionForm as F, Operands,
    R5900,
};
use std::fmt::Debug;
use typed_isa_core::{
    ControlAction, ControlFlow, ControlTarget, DelaySlot, DelaySlotExecution, TypedIsa,
};
use vr4300::{
    AnalysisPoint as VrAt, EqualityCondition, GeneralRegister as R, Instruction as Vr, Vr4300Fr0,
    Vr4300Fr1,
};

fn branch<P: Debug + Eq, I: Debug + Eq, B: Debug + Eq>(
    flow: ControlFlow<P, I, B>,
    target: P,
    slot: P,
    next: P,
    likely: bool,
) {
    assert_eq!(
        flow,
        ControlFlow {
            action: ControlAction::Transfer {
                target: ControlTarget::Direct(target)
            },
            fallthrough: Some(next),
            delay_slot: Some(DelaySlot {
                point: slot,
                execution: if likely {
                    DelaySlotExecution::WhenTransferOccurs
                } else {
                    DelaySlotExecution::Always
                }
            })
        }
    );
}

fn check(rows: &mut Rows, pc: u64, i: u32, jump: bool, flag: bool) {
    let (vr, ee, tag) = if jump {
        (
            "vr_jump",
            "ee_jump",
            if flag { 0x0c00_0000 } else { 0x0800_0000 },
        )
    } else {
        (
            "vr_branch",
            "ee_branch",
            if flag { 0x5088_0000 } else { 0x1088_0000 },
        )
    };
    let v = rows.read_as(vr, pc, i);
    let e = rows.read(ee, pc as u32, i);
    assert_eq!(e.word, tag | i);
    assert_eq!(v.word, u64::from(e.word));
    assert_eq!(
        e.offset,
        if jump {
            i as i32 * 4
        } else {
            i32::from(i as i16) * 4
        }
    );
    assert_eq!(v.offset, e.offset);

    let target = e.target.unwrap();
    let op = if jump {
        Ee::new(if flag { F::Jal } else { F::J }, Operands::Jump { target })
    } else {
        Ee::new(
            if flag { F::Beql } else { F::Beq },
            Operands::BranchTwo {
                left: G::A0,
                right: G::T0,
                target,
            },
        )
    }
    .unwrap();
    let facts = placed::<R5900>(&EeAt::new(e.pc), &e.word.to_le_bytes(), op);
    let slot = EeAt::new(e.pc.wrapping_add(4));
    let next = EeAt::new(e.pc.wrapping_add(8));
    if jump {
        transfer(
            facts.control_flow,
            EeAt::new(target),
            None,
            flag.then_some(next),
            Some(slot),
        );
    } else {
        branch(facts.control_flow, EeAt::new(target), slot, next, flag);
    }

    let bytes = e.word.to_be_bytes();
    let Some(target) = v.target else {
        let err = vr4300::DecodeError::AddressOverflow { address: pc };
        assert_eq!(Vr4300Fr0::decode_one(&bytes, &pc), Err(err.clone()));
        assert_eq!(Vr4300Fr1::decode_one(&bytes, &pc), Err(err));
        return;
    };
    let op = if jump {
        Vr::Jump { link: flag, target }
    } else {
        Vr::EqualityBranch {
            condition: EqualityCondition::Equal,
            likely: flag,
            left: R::A0,
            right: R::T0,
            target,
        }
    };
    let at = VrAt::new(pc);
    let a = placed::<Vr4300Fr0>(&at, &bytes, op);
    let b = placed::<Vr4300Fr1>(&at, &bytes, op);
    let slot = VrAt::new(pc + 4);
    let next = VrAt::new(pc.wrapping_add(8));
    for flow in [a.control_flow, b.control_flow] {
        if jump {
            transfer(
                flow,
                VrAt::new(target),
                None,
                flag.then_some(next),
                Some(slot),
            );
        } else {
            branch(flow, VrAt::new(target), slot, next, flag);
        }
    }
}

pub fn compare(rows: &mut Rows) {
    for i in 0..=0xffff {
        for likely in [false, true] {
            check(rows, 0x1_ffff_fffc, i, false, likely);
        }
    }
    for pc in [0, 1 << 63, u64::MAX - 7, u64::MAX - 3] {
        for i in [0, 1, 2, 0x7fff, 0x8000, 0xfffe, 0xffff] {
            for likely in [false, true] {
                check(rows, pc, i, false, likely);
            }
        }
    }
    for pc in [
        0,
        0x0fff_fffc,
        0xffff_fffc,
        0x1234_5678_afff_fffc,
        0xffff_ffff_8000_0000,
        u64::MAX - 7,
        u64::MAX - 3,
    ] {
        for i in bit_cases(26) {
            for link in [false, true] {
                check(rows, pc, i, true, link);
            }
        }
    }
}
