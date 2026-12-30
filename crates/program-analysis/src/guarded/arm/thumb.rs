//! DDI 0100I A7.1.13. `B<cond>` executes unconditionally and selects
//! one successor using the old flags. No other Thumb instruction is
//! predicated on these profiles.
use super::{Guard, flag, passes};
use crate::memory::arm_guard::thumb;
use arm7tdmi::{AnalysisPoint, Arm7TdmiThumb, Location, ThumbInstruction as I};
use typed_isa_core::ProfileSemantics;

macro_rules! thumb {
    ($profile:ty, $shared:expr) => {
        impl Guard for $profile {
            fn flag_value(flags: u8, location: &Location) -> Option<u32> {
                flag(flags, location)
            }

            fn taken(ins: &Self::Instruction, flags: u8) -> Option<bool> {
                match $shared(*ins)? {
                    I::ConditionalBranch { condition, .. } => Some(passes(condition, flags)),
                    _ => None,
                }
            }

            fn next_flags(
                ins: &Self::Instruction,
                point: &AnalysisPoint,
                facts: &ProfileSemantics<Self>,
                flags: u8,
                read: impl Fn(&Location) -> Option<u32> + Copy,
            ) -> u32 {
                thumb::flags(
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
                if let Some(
                    op @ (I::Alu { .. }
                    | I::ShiftImmediate { .. }
                    | I::Immediate { .. }
                    | I::AddSubtract { .. }),
                ) = $shared(*ins)
                {
                    // All such register writes are to a single unbanked low register.
                    return thumb::word(op, flags, |r| {
                        read(&Location::Register(point.register_location(r)))
                    });
                }
                crate::written_constant::<Self>(ins, point, facts, location, read)
            }
        }
    };
}

thumb!(Arm7TdmiThumb, Some);
#[cfg(feature = "arm946e-s")]
thumb!(arm946e_s::Arm946EsThumb, |op| match op {
    arm946e_s::ThumbInstruction::Armv4T(shared) => Some(shared),
    _ => None,
});
