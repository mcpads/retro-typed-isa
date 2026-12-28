//! ARM DDI 0100I A2 register organization, LDM (1–3), STM (1–2).
//! S selects a User-bank transfer except for LDM including PC. That is
//! an exception return, with the list read in the active register bank.
use super::*;
use arm7tdmi::{
    AnalysisPoint,
    BlockAddressing::IncrementAfter,
    Location, MemoryAddress, MemoryLocation, MemoryWidth,
    ProcessorMode::{self, *},
    RegisterBank as Bank, RegisterList,
    RegisterLocation::{self, *},
    StatusLocation,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence, ControlAction, StaticSemantics,
};

fn location(mode: ProcessorMode, n: u32) -> RegisterLocation {
    let register = reg(n);
    match n {
        0..=7 => Unbanked(register),
        15 => ProgramCounter,
        _ if mode == Unknown => CurrentUnknown(register),
        8..=12 => High {
            register,
            bank: if mode == Fiq {
                Bank::Fiq
            } else {
                Bank::UserSystem
            },
        },
        _ => Banked {
            register,
            bank: match mode {
                User | System => Bank::UserSystem,
                Fiq => Bank::Fiq,
                Irq => Bank::Irq,
                Supervisor => Bank::Supervisor,
                Abort => Bank::Abort,
                Undefined => Bank::Undefined,
                Unknown => unreachable!(),
            },
        },
    }
}

#[test]
fn block_user_bank_and_exception_returns() {
    for mode in [
        User, System, Fiq, Irq, Supervisor, Abort, Undefined, Unknown,
    ] {
        let at = AnalysisPoint::arm(PC, mode);
        let sp = location(mode, 13);
        for user_registers in [false, true] {
            for load in [false, true] {
                for mask in 1..=u16::MAX {
                    let i = A::BlockTransfer {
                        condition: Always,
                        load,
                        addressing: IncrementAfter,
                        write_back: false,
                        user_registers,
                        base: reg(13),
                        registers: RegisterList::new(mask).unwrap(),
                    };
                    let v4 = V4::semantics(&i, &at);
                    let v5 = V5::semantics(&B::Armv4T(i), &at);
                    if user_registers && matches!(mode, User | System) {
                        assert!(v4.is_err() && v5.is_err(), "{mode:?} {i:?}");
                        continue;
                    }
                    let returning = user_registers && load && mask & 0x8000 != 0;
                    let transfer = if user_registers && !returning {
                        User
                    } else {
                        mode
                    };
                    let mut expected = Vec::with_capacity(20);
                    expected.push((Read, Location::Register(sp)));
                    for n in 0..16 {
                        if mask & (1 << n) != 0 {
                            let r = location(transfer, n);
                            if load || r != sp {
                                expected
                                    .push((if load { Write } else { Read }, Location::Register(r)));
                            }
                        }
                    }
                    expected.push((
                        if load { Read } else { Write },
                        Location::Memory(MemoryLocation {
                            address: MemoryAddress::ArmBlock {
                                base: sp,
                                addressing: IncrementAfter,
                            },
                            width: MemoryWidth::Known(4 * mask.count_ones() as u8),
                        }),
                    ));
                    if returning {
                        let saved = if mode == Unknown {
                            StatusLocation::SavedUnknown
                        } else {
                            StatusLocation::Saved(mode)
                        };
                        expected.push((Read, Location::Status(saved)));
                        expected.push((Write, Location::Status(StatusLocation::Current)));
                    }
                    for (v5t, facts) in [(false, v4.unwrap()), (true, v5.unwrap())] {
                        let mut remaining = expected.clone();
                        // A4.1.20 LDM (1) writes T from value[0] starting at
                        // ARMv5. LDM (3) instead restores all of CPSR from SPSR.
                        if v5t && !user_registers && load && mask & 0x8000 != 0 {
                            remaining.push((
                                Write,
                                Location::ControlBit(arm7tdmi::ControlBit::ThumbState),
                            ));
                        }
                        for a in facts.location_accesses {
                            assert_eq!(a.occurrence, AccessOccurrence::Always);
                            let j = remaining
                                .iter()
                                .position(|&(k, l)| (k, l) == (a.kind, a.location))
                                .unwrap_or_else(|| panic!("{mode:?} {i:?}, unexpected {a:?}"));
                            remaining.swap_remove(j);
                        }
                        assert!(
                            remaining.is_empty(),
                            "{mode:?} {i:?}, missing {remaining:?}"
                        );
                        assert_eq!(
                            matches!(
                                facts.control_flow.action,
                                ControlAction::ExceptionReturn { .. }
                            ),
                            returning
                        );
                    }
                }
            }
        }
    }
}

mod stack;
