//! IDT R30xx Appendix A and ALLEGREX integer branches. Predicates use
//! the incoming GPRs, before the link write or the slot. The graph owns
//! the distinction between mandatory and taken-only slots.
use super::Guard;
use typed_isa_core::ProfileSemantics;

// Integer branches have no implicit status inputs. Zero is a constant
// even when the caller omitted it from the tracked locations.
fn registers<R: Eq, L>(
    zero: R,
    location: fn(R) -> L,
    read: impl Fn(&L) -> Option<u32>,
) -> impl Fn(R) -> Option<u32> {
    move |r| {
        if r == zero {
            Some(0)
        } else {
            read(&location(r))
        }
    }
}

fn equal<R: Eq>(left: R, right: R, reg: impl Fn(R) -> Option<u32>) -> Option<bool> {
    Some(left == right || reg(left)? == reg(right)?)
}

macro_rules! integer_state {
    ($gpr:path) => {
        const ENTRY: u16 = 1;

        fn flag_value(_: u8, _: &Self::Location) -> Option<u32> {
            None
        }

        fn next_flags(
            _: &Self::Instruction,
            _: &Self::AnalysisPoint,
            _: &ProfileSemantics<Self>,
            _: u8,
            _: impl Fn(&Self::Location) -> Option<u32> + Copy,
        ) -> u16 {
            Self::ENTRY
        }

        fn fits_value(l: &Self::Location, n: u32) -> bool {
            <Self as crate::RegisterProfile>::initial(l).is_none_or(|v| v == n)
        }

        fn scratch_location(location: &Self::Location) -> bool {
            matches!(location, $gpr(_))
        }
    };
}

#[cfg(feature = "psx-r3000a")]
impl Guard for psx_r3000a::PsxR3000A {
    integer_state!(psx_r3000a::Location::Gpr);

    fn register_branch(ins: &Self::Instruction) -> bool {
        use psx_r3000a::Instruction::*;
        matches!(
            ins,
            Beq { .. }
                | Bne { .. }
                | Bltz { .. }
                | Bgez { .. }
                | Blez { .. }
                | Bgtz { .. }
                | Bltzal { .. }
                | Bgezal { .. }
        )
    }

    fn branch(
        ins: &Self::Instruction,
        _: u8,
        read: impl Fn(&Self::Location) -> Option<u32>,
    ) -> Option<bool> {
        use psx_r3000a::{Instruction::*, Location::Gpr, Register};
        let reg = registers(Register::ZERO, Gpr, read);
        Some(match *ins {
            Beq { rs, rt, .. } => equal(rs, rt, reg)?,
            Bne { rs, rt, .. } => !equal(rs, rt, reg)?,
            Bltz { rs, .. } | Bltzal { rs, .. } => (reg(rs)? as i32) < 0,
            Bgez { rs, .. } | Bgezal { rs, .. } => (reg(rs)? as i32) >= 0,
            Blez { rs, .. } => (reg(rs)? as i32) <= 0,
            Bgtz { rs, .. } => (reg(rs)? as i32) > 0,
            _ => return None,
        })
    }
}

#[cfg(feature = "allegrex")]
impl Guard for allegrex::Allegrex {
    integer_state!(allegrex::Location::GeneralRegister);

    fn register_branch(ins: &Self::Instruction) -> bool {
        use allegrex::Instruction::*;
        matches!(ins, EqualityBranch { .. } | SignBranch { .. })
    }

    fn branch(
        ins: &Self::Instruction,
        _: u8,
        read: impl Fn(&Self::Location) -> Option<u32>,
    ) -> Option<bool> {
        use allegrex::{
            EqualityCondition, GeneralRegister, Instruction, Location::GeneralRegister as G,
            SignCondition::*,
        };
        let reg = registers(GeneralRegister::ZERO, G, read);
        match *ins {
            Instruction::EqualityBranch {
                condition,
                left,
                right,
                ..
            } => Some(equal(left, right, reg)? == (condition == EqualityCondition::Equal)),
            Instruction::SignBranch {
                condition, source, ..
            } => {
                let value = reg(source)? as i32;
                Some(match condition {
                    LessThanZero => value < 0,
                    GreaterThanOrEqualZero => value >= 0,
                    LessThanOrEqualZero => value <= 0,
                    GreaterThanZero => value > 0,
                })
            }
            // FPU and VFPU condition bits are outside the integer domain.
            _ => None,
        }
    }

    fn written(
        ins: &Self::Instruction,
        point: &Self::AnalysisPoint,
        facts: &ProfileSemantics<Self>,
        _: u8,
        location: &Self::Location,
        read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> Option<u32> {
        use allegrex::{
            ConditionalMoveCondition, GeneralRegister, Instruction, Location::GeneralRegister as G,
        };
        let Instruction::ConditionalMove {
            condition,
            destination,
            source,
            condition_register,
        } = *ins
        else {
            return crate::written_constant::<Self>(ins, point, facts, location, read);
        };
        // MIPS32 Vol. II, MOVZ and MOVN. The old destination survives on
        // the false arm. Read only the selected operand when known.
        let reg = registers(GeneralRegister::ZERO, G, read);
        let move_on_zero = condition == ConditionalMoveCondition::Zero;
        if let Some(test) = reg(condition_register) {
            return if (test == 0) == move_on_zero {
                reg(source)
            } else {
                reg(destination)
            };
        }
        // On the zero arm an aliased operand is zero even if the test
        // itself was unknown. Claim a result only if both arms agree.
        let moved = if move_on_zero && source == condition_register {
            0
        } else {
            reg(source)?
        };
        let retained = if !move_on_zero && destination == condition_register {
            0
        } else {
            reg(destination)?
        };
        (moved == retained).then_some(moved)
    }
}

#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
