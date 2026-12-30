//! Toshiba CPU900H-44, -57, -77, -85/86, -127, -138 and -155.
//! Bind relative register names at the instruction, never at the entry.
//! Only C has an individual location. The key cannot reconstruct F or SR.
use super::{
    Guard,
    alu::{C, S, V, Z},
    status::{matching, status},
};
use crate::profiles::tlcs900h::{SP, View};
use ::tlcs900h::{
    AnalysisPoint, ArithmeticOperation as Alu, Condition, DestinationMemoryInstruction as D,
    ImplicitState, Instruction as I, Location as L, MainInstruction as M, MemoryAddress,
    OperandSize, RegisterInstruction as R, Tlcs900H,
};
use typed_isa_core::{AccessKind, ProfileSemantics};
mod arithmetic;

fn test(cc: Condition, flags: u8) -> bool {
    use Condition::*;
    let (s, z, c, v) = (
        flags & S != 0,
        flags & Z != 0,
        flags & C != 0,
        flags & V != 0,
    );
    match cc {
        False => false,
        LessThan => s != v,
        LessOrEqual => z || s != v,
        UnsignedLessOrEqual => c || z,
        ParityEvenOrOverflow => v,
        Minus => s,
        Zero => z,
        Carry => c,
        True => true,
        GreaterOrEqual => s == v,
        GreaterThan => !z && s == v,
        UnsignedGreaterThan => !c && !z,
        ParityOddOrNoOverflow => !v,
        Plus => !s,
        NotZero => !z,
        NotCarry => !c,
    }
}

fn destination(ins: &I) -> Option<Condition> {
    let I::DestinationMemory(op) = ins else {
        return None;
    };
    match op.instruction {
        D::Jump(cc) | D::Call(cc) | D::Return(cc) => Some(cc),
        _ => None,
    }
}

fn carry(op: M, flags: u8) -> Option<u8> {
    let set = match op {
        M::ResetCarry => false,
        M::SetCarry => true,
        M::ComplementCarry => flags & C == 0,
        M::ZeroToCarry => flags & Z == 0,
        _ => return None,
    };
    Some((flags & !C) | if set { C } else { 0 })
}

impl Guard for Tlcs900H {
    fn flag_value(flags: u8, l: &L) -> Option<u32> {
        (*l == L::CarryFlag).then_some(u32::from(flags & C != 0))
    }

    fn fits_value(l: &L, n: u32) -> bool {
        match *l {
            L::CarryFlag => n <= 1,
            L::Flags => n <= 0xff,
            L::Status => n <= 0xffff,
            L::Implicit(ImplicitState::RegisterFilePointer) => n <= 3,
            L::Implicit(ImplicitState::InterruptMask) => n <= 7,
            _ => View::fixed(l).is_some_and(|v| n <= v.mask()),
        }
    }

    fn scratch_location(l: &L) -> bool {
        View::fixed(l).is_some() || matches!(l, L::Flags | L::CarryFlag)
    }

    fn executes(ins: &I, flags: u8) -> bool {
        destination(ins).is_none_or(|cc| test(cc, flags))
    }

    fn register_branch(ins: &I) -> bool {
        destination(ins).is_some_and(|cc| !matches!(cc, Condition::True | Condition::False))
    }

    fn branch_at(
        ins: &I,
        at: &AnalysisPoint,
        flags: u8,
        read: impl Fn(&L) -> Option<u32>,
    ) -> Option<bool> {
        match *ins {
            I::Main(M::JumpRelative { condition, .. } | M::JumpRelativeLong { condition, .. }) => {
                Some(test(condition, flags))
            }
            I::Register(op) if matches!(op.instruction, R::DecrementJump(_)) => {
                let counter = View::selected(at.current_bank, op.register, op.size)?;
                Some(counter.read(&read)? != 1)
            }
            _ => Some(test(destination(ins)?, flags)),
        }
    }

    fn next_flags(
        ins: &I,
        at: &AnalysisPoint,
        facts: &ProfileSemantics<Self>,
        flags: u8,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> u32 {
        match *ins {
            I::Main(m) => {
                if let Some(next) = carry(m, flags) {
                    return 1 << next;
                }
            }
            I::Register(op) => {
                if let Some(result) = arithmetic::evaluate(op, at.current_bank, flags, &read) {
                    return result.states;
                }
                match op.instruction {
                    R::Increment(_) | R::Decrement(_) if op.size == OperandSize::Byte => {
                        return matching(Self::ENTRY, C, flags & C);
                    }
                    R::ArithmeticCurrent {
                        operation: Alu::And | Alu::Or | Alu::Xor,
                        ..
                    }
                    | R::ArithmeticImmediate {
                        operation: Alu::And | Alu::Or | Alu::Xor,
                        ..
                    } => return matching(Self::ENTRY, C, 0),
                    _ => {}
                }
            }
            _ => {}
        }
        // A write naming C alone aliases F without changing S, Z or P/V.
        if facts
            .location_accesses
            .iter()
            .any(|a| a.kind == AccessKind::Write && matches!(a.location, L::Flags | L::Status))
        {
            return status::<Self>(ins, at, facts, flags, read, &[(L::CarryFlag, C)]);
        }
        if facts.may_write::<Self>(&L::CarryFlag) {
            (1 << flags) | (1 << (flags ^ C))
        } else {
            1 << flags
        }
    }

    fn written(
        ins: &I,
        at: &AnalysisPoint,
        facts: &ProfileSemantics<Self>,
        flags: u8,
        l: &L,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> Option<u32> {
        let tracked = View::fixed(l)?;
        match *ins {
            I::Register(op) => {
                if let R::SetCondition(cc) = op.instruction {
                    let dest = View::selected(at.current_bank, op.register, op.size)?;
                    return tracked.merge(dest, test(cc, flags).into(), &read);
                }
                if let Some(r) = arithmetic::evaluate(op, at.current_bank, flags, &read) {
                    return tracked.merge(r.dest, r.value, &read);
                }
            }
            I::DestinationMemory(op) => {
                // On a missed CALL or RET the whole step was skipped.
                // A simultaneous address update can alias the push itself.
                let delta = match op.instruction {
                    D::Call(_)
                        if !matches!(
                            op.destination,
                            MemoryAddress::PreDecrement { .. }
                                | MemoryAddress::PostIncrement { .. }
                        ) =>
                    {
                        Some(-4)
                    }
                    D::Return(_) => Some(4),
                    _ => None,
                };
                if let Some(delta) = delta {
                    return tracked.merge(SP, SP.read(&read)?.wrapping_add_signed(delta), &read);
                }
            }
            _ => {}
        }
        crate::written_constant::<Self>(ins, at, facts, l, read)
    }
}

#[cfg(kani)]
mod proofs;
