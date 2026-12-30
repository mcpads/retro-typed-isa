//! ARM DDI 0100I A3.2, A4 and A5. Each transfer reads registers and
//! the CPSR from one incoming assignment. The common worklist supplies
//! the identity transfer when that assignment fails the condition.
use super::Guard;
use crate::{
    memory::arm_guard::{executed_flags, executed_word, passes},
    profiles::arm::{block_delta, indexed_write_back, product},
};
use arm7tdmi::{AnalysisPoint, Arm7TdmiArm, ArmInstruction, Flag, Location, Register};
use typed_isa_core::{LocationAccess, ProfileSemantics};

fn flag(nzcv: u8, location: &Location) -> Option<u32> {
    let mask = match location {
        Location::Flag(Flag::Negative) => 8,
        Location::Flag(Flag::Zero) => 4,
        Location::Flag(Flag::Carry) => 2,
        Location::Flag(Flag::Overflow) => 1,
        _ => return None,
    };
    Some(u32::from(nzcv & mask != 0))
}

fn written(
    shared: Option<ArmInstruction>,
    point: &AnalysisPoint,
    accesses: &[LocationAccess<Location>],
    nzcv: u8,
    location: &Location,
    read: impl Fn(&Location) -> Option<u32>,
) -> Option<u32> {
    let reg = |r| Location::Register(point.register_location(r));
    if let Some(op) = shared {
        match op {
            ArmInstruction::DataProcessing {
                operation,
                destination,
                ..
            } => {
                if operation.is_test() || *location != reg(destination) {
                    return None;
                }
                return executed_word(op, nzcv, |r| read(&reg(r)));
            }
            ArmInstruction::Multiply { .. } | ArmInstruction::MultiplyLong { .. } => {
                return product(&op, |r| read(&reg(r)))?.word(point, location);
            }
            ArmInstruction::BlockTransfer { .. } => {
                let delta = block_delta(&op, point, location)?;
                // DDI 0100I A2.7. Register arithmetic is modular. The
                // separate block projection checks a nonwrapping update
                // and the memory policy still checks the complete span.
                return Some(read(location)?.wrapping_add_signed(delta));
            }
            ArmInstruction::Branch { link: true, .. } if *location == reg(Register::LINK) => {
                return point.location.checked_add(4);
            }
            _ => {}
        }
    }
    // Includes ARM946E-S doublewords. Loaded data stays unknown.
    indexed_write_back(accesses, location, Some(nzcv & 2 != 0), read)
}

macro_rules! arm {
    ($profile:ty, $shared:expr) => {
        impl Guard for $profile {
            fn flag_value(flags: u8, location: &Location) -> Option<u32> {
                flag(flags, location)
            }

            fn executes(ins: &Self::Instruction, flags: u8) -> bool {
                passes(ins.condition(), flags)
            }

            fn next_flags(
                ins: &Self::Instruction,
                point: &AnalysisPoint,
                facts: &ProfileSemantics<Self>,
                flags: u8,
                read: impl Fn(&Location) -> Option<u32> + Copy,
            ) -> u32 {
                executed_flags(
                    $shared(*ins),
                    flags,
                    |r| read(&Location::Register(point.register_location(r))),
                    |f| facts.may_write::<Self>(&Location::Flag(f)),
                )
                .into()
            }

            fn written(
                ins: &Self::Instruction,
                point: &AnalysisPoint,
                facts: &ProfileSemantics<Self>,
                flags: u8,
                location: &Location,
                read: impl Fn(&Location) -> Option<u32> + Copy,
            ) -> Option<u32> {
                written(
                    $shared(*ins),
                    point,
                    &facts.location_accesses,
                    flags,
                    location,
                    read,
                )
            }
        }
    };
}

arm!(Arm7TdmiArm, Some);
#[cfg(feature = "arm946e-s")]
arm!(arm946e_s::Arm946EsArm, |op| match op {
    arm946e_s::ArmInstruction::Armv4T(shared) => Some(shared),
    _ => None,
});

mod thumb;

#[cfg(kani)]
mod proofs;
