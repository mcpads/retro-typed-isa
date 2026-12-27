//! ARM DDI 0100I A2.4. Build physical locations from the mode bytes
//! in the manual and the owners supplied by Lean.
use super::Rows;
#[path = "../../predicates/banks.rs"]
mod banks;
use arm7tdmi::{
    AnalysisPoint as At, Arm7TdmiArm, Arm7TdmiThumb, Location, ProcessorMode, Register,
    RegisterBank as Bank, RegisterLocation as R,
};
use arm946e_s::{Arm946EsArm, Arm946EsThumb};
use typed_isa_core::{StaticSemantics, StorageRelation};

pub(super) struct File {
    pub mode: ProcessorMode,
    pub regs: [Location; 16],
}

fn physical(index: u8, code: u32) -> Location {
    let register = Register::new(index).unwrap();
    let bank = || match code {
        0x10 => Bank::UserSystem,
        0x11 => Bank::Fiq,
        0x12 => Bank::Irq,
        0x13 => Bank::Supervisor,
        0x17 => Bank::Abort,
        0x1b => Bank::Undefined,
        _ => panic!("invalid bank {code}"),
    };
    Location::Register(match index {
        0..=7 if code == 0 => R::Unbanked(register),
        8..=12 => R::High {
            register,
            bank: bank(),
        },
        13..=14 => R::Banked {
            register,
            bank: bank(),
        },
        15 if code == 0 => R::ProgramCounter,
        _ => panic!("unexpected bank for R{index}"),
    })
}

pub(super) fn compare(rows: &mut Rows) -> [File; 7] {
    let files = banks::MODES.map(|(code, mode)| {
        let owners: [u32; 16] = rows.expected("arm-bank", &[code]).try_into().unwrap();
        let regs = std::array::from_fn(|i| physical(i as u8, owners[i]));
        for at in [At::arm(0, mode), At::thumb(0, mode)] {
            for (i, loc) in regs.iter().enumerate() {
                let r = Register::new(i as u8).unwrap();
                assert_eq!(
                    &Location::Register(at.register_location(r)),
                    loc,
                    "ARM bank {mode:?} R{i}"
                );
            }
        }
        File { mode, regs }
    });
    for a in &files {
        for b in &files {
            for (i, left) in a.regs.iter().enumerate() {
                let shared = banks::shared(a.mode, b.mode, i as u8);
                assert_eq!(shared, left == &b.regs[i]);
                for (j, right) in b.regs.iter().enumerate() {
                    let expected = if i == j && shared {
                        StorageRelation::Same
                    } else {
                        StorageRelation::Disjoint
                    };
                    for actual in [
                        Arm7TdmiArm::storage_relation(left, right),
                        Arm7TdmiThumb::storage_relation(left, right),
                        Arm946EsArm::storage_relation(left, right),
                        Arm946EsThumb::storage_relation(left, right),
                    ] {
                        assert_eq!(actual, expected, "ARM storage relation {left:?} {right:?}");
                    }
                }
            }
        }
    }
    files
}
