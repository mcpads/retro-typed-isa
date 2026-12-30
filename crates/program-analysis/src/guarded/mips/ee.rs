//! EE Core Instruction Set v6.0 pp. 30–45 and 87–88.
//! Integer branches and conditional moves test bits 63..0. Either
//! known word can disprove equality even if the other one is missing.
use super::{Guard, ProfileSemantics};
use crate::profiles::r5900::{lane, view};
use r5900::{
    GeneralRegister as R, Instruction, InstructionForm as F, Location as L, Operands as O, R5900,
};

#[derive(Clone, Copy)]
struct Scalar {
    low: Option<u32>,
    high: Option<u32>,
}

impl Scalar {
    fn read(r: R, read: impl Fn(&L) -> Option<u32>) -> Self {
        let part = |upper| {
            if r == R::ZERO {
                Some(0)
            } else {
                read(&lane(r, upper))
            }
        };
        Self {
            low: part(false),
            high: part(true),
        }
    }

    fn equal(self, other: Self) -> Option<bool> {
        if self.low.zip(other.low).is_some_and(|(x, y)| x != y)
            || self.high.zip(other.high).is_some_and(|(x, y)| x != y)
        {
            return Some(false);
        }
        Some(self.low? == other.low? && self.high? == other.high?)
    }

    fn zero(self) -> Option<bool> {
        self.equal(Self {
            low: Some(0),
            high: Some(0),
        })
    }

    fn sign_test(self, form: F) -> Option<bool> {
        let negative = (self.high? as i32) < 0;
        Some(match form {
            F::Bltz | F::Bltzl | F::Bltzal | F::Bltzall => negative,
            F::Bgez | F::Bgezl | F::Bgezal | F::Bgezall => !negative,
            F::Blez | F::Blezl => negative || self.zero()?,
            F::Bgtz | F::Bgtzl => !negative && !self.zero()?,
            _ => return None,
        })
    }
}

impl Guard for R5900 {
    integer_state!(L::General);

    fn register_branch(ins: &Instruction) -> bool {
        matches!(ins.operands(), O::BranchOne { .. } | O::BranchTwo { .. })
    }

    fn branch(ins: &Instruction, _: u8, read: impl Fn(&L) -> Option<u32>) -> Option<bool> {
        let value = |r| Scalar::read(r, &read);
        match *ins.operands() {
            O::BranchOne { source, .. } => value(source).sign_test(ins.form()),
            O::BranchTwo { left, right, .. } => {
                let equal = left == right || value(left).equal(value(right))?;
                match ins.form() {
                    F::Beq | F::Beql => Some(equal),
                    F::Bne | F::Bnel => Some(!equal),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn written(
        ins: &Instruction,
        point: &Self::AnalysisPoint,
        facts: &ProfileSemantics<Self>,
        _: u8,
        location: &L,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> Option<u32> {
        let (
            form @ (F::Movz | F::Movn),
            &O::ThreeGeneral {
                destination,
                left: source,
                right: test,
            },
        ) = (ins.form(), ins.operands())
        else {
            return crate::written_constant::<Self>(ins, point, facts, location, read);
        };
        let (r, upper) = view(location)?;
        if r != destination {
            return None;
        }
        move_part(form == F::Movz, destination, source, test, upper, read)
    }
}

pub(super) fn move_part(
    on_zero: bool,
    destination: R,
    source: R,
    test: R,
    upper: bool,
    read: impl Fn(&L) -> Option<u32> + Copy,
) -> Option<u32> {
    if destination == R::ZERO {
        return Some(0);
    }
    // The condition always spans both words. A word selected from an
    // aliased test register on its zero arm is necessarily zero.
    let part = |reg, zero| {
        if reg == R::ZERO || (zero && reg == test) {
            Some(0)
        } else {
            read(&lane(reg, upper))
        }
    };
    match Scalar::read(test, read).zero() {
        Some(zero) => part(if zero == on_zero { source } else { destination }, zero),
        None => {
            let moved = part(source, on_zero)?;
            (moved == part(destination, !on_zero)?).then_some(moved)
        }
    }
}
