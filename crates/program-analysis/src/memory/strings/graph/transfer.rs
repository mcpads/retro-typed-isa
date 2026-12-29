//! NEC U11301E pp. 25–36 (branches), 69–71 (DBNZ family), 124–128
//! (repeat prefixes), Appendix A. The comparison tests the result of
//! each iteration. A stale incoming condition cannot skip the first one.
use super::{
    AnalysisPoint, CodeLocation, Direction, I, L, MAX_ALTERNATIVES, Repeat, Row, StringProfile,
};
use crate::{
    memory::strings::{Exit, Flags},
    profiles::v30::word,
    written_constant,
};
use typed_isa_core::ProfileSemantics;
use v30::{Condition, Flag, LoopCondition, Register8, Register16 as W};

pub(super) fn directions(known: Option<Direction>) -> impl Iterator<Item = Direction> {
    [Direction::Forward, Direction::Backward]
        .into_iter()
        .filter(move |&dir| known.is_none_or(|d| d == dir))
}

// Split the two directions even when DF is not in the tracked register
// inventory. Preserve known comparison outcomes together with their count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Status {
    dir: Direction,
    zero: Option<bool>,
    carry: Option<bool>,
}

impl Status {
    pub(super) fn entry(dir: Direction) -> Self {
        Self {
            dir,
            zero: None,
            carry: None,
        }
    }

    fn flag(self, l: &L) -> Option<u32> {
        match l {
            L::Flag(Flag::Direction) => Some(u32::from(self.dir == Direction::Backward)),
            L::Flag(Flag::Zero) => self.zero.map(u32::from),
            L::Flag(Flag::Carry) => self.carry.map(u32::from),
            _ => None,
        }
    }

    pub(super) fn install(self, locations: &[L], row: &mut [Option<u32>]) {
        for (l, cell) in locations.iter().zip(row) {
            if matches!(l, L::Flag(Flag::Direction | Flag::Zero | Flag::Carry)) {
                *cell = self.flag(l);
            }
        }
    }

    // Keep equality and unsigned borrow paired across later branches.
    // Only a comparison constrains the pair. At CX=0 the incoming flags
    // can have been set independently, for example by STC after CMP.
    fn outcomes(self, flags: Flags, mut emit: impl FnMut(Self)) {
        if flags == Flags::Unchanged {
            emit(self);
            return;
        }
        for (zero, carry) in [(false, true), (true, false), (false, false)] {
            if flags.permits((false, false), (zero, carry)) {
                emit(Self {
                    zero: Some(zero),
                    carry: Some(carry),
                    ..self
                });
            }
        }
    }

    fn branch(self, op: &I, cx: Option<u16>) -> Option<bool> {
        use Condition::*;
        Some(match op {
            I::Loop { condition, .. } => {
                cx?.wrapping_sub(1) != 0
                    && match condition {
                        LoopCondition::Always => true,
                        LoopCondition::Equal => self.zero?,
                        LoopCondition::NotEqual => !self.zero?,
                    }
            }
            I::Jcc { cond, .. } => match cond {
                Cxz => cx? == 0,
                E => self.zero?,
                Ne => !self.zero?,
                B => self.carry?,
                Nb => !self.carry?,
                Be => self.carry? || self.zero?,
                A => !self.carry? && !self.zero?,
                _ => return None,
            },
            _ => return None,
        })
    }
}

fn counter(cx: u16, l: &L) -> Option<u32> {
    Some(u32::from(match l {
        L::Register16(W::CX) => cx,
        L::Register8(Register8::CL) => cx & 255,
        L::Register8(Register8::CH) => cx >> 8,
        _ => return None,
    }))
}

fn project(end: Exit, l: &L) -> Option<u32> {
    match l {
        L::Register16(W::SI) => end.si.map(u32::from),
        L::Register16(W::DI) => end.di.map(u32::from),
        _ => counter(end.cx, l),
    }
}

fn bare(mut ins: &I) -> &I {
    while let I::SegmentOverride { instruction, .. } | I::BusLock(instruction) = ins {
        ins = instruction;
    }
    ins
}

// Caller consults the profile's writes first, so unused indices survive.
fn scalar_index(op: &I, dir: Direction, index: u16) -> Option<u32> {
    use I::*;
    let width = match op {
        Movsb | Lodsb | Stosb | Cmpsb | Scasb => 1,
        Movsw | Lodsw | Stosw | Cmpsw | Scasw => 2,
        _ => return None,
    };
    Some(u32::from(match dir {
        Direction::Forward => index.wrapping_add(width),
        Direction::Backward => index.wrapping_sub(width),
    }))
}

pub(super) struct Transfer<'a, S: StringProfile> {
    pub(super) instruction: &'a S::Instruction,
    pub(super) point: &'a AnalysisPoint,
    pub(super) facts: &'a ProfileSemantics<S>,
    pub(super) locations: &'a [L],
    pub(super) status: Status,
    pub(super) row: &'a Row,
}

impl<S: StringProfile> Transfer<'_, S> {
    pub(super) fn read(&self, l: &L) -> Option<u32> {
        self.status
            .flag(l)
            .or_else(|| self.row[self.locations.iter().position(|r| r == l)?])
    }

    pub(super) fn decision(&self, branches: &mut [bool; 2]) -> Option<bool> {
        let op = bare(S::as_series(self.instruction));
        if !matches!(op, I::Jcc { .. } | I::Loop { .. }) {
            return None;
        }
        let taken = self.status.branch(op, word(W::CX, |l| self.read(l)));
        if let Some(direction) = taken {
            branches[usize::from(direction)] = true;
        } else {
            *branches = [true; 2];
        }
        taken
    }

    pub(super) fn follows(&self, taken: Option<bool>, dest: CodeLocation) -> bool {
        let flow = &self.facts.control_flow;
        let (Some(take), Some((target, _)), Some(next)) =
            (taken, flow.action.direct_transfer(), &flow.fallthrough)
        else {
            return true;
        };
        let direct = target.location == dest;
        let sequential = next.location == dest;
        // A shared destination can satisfy either arm. Never remove an
        // unclassified structural edge or compare by flattened bus address.
        direct == sequential || direct == take
    }

    fn scalar(&self, mut emit: impl FnMut(Status, Row)) {
        let op = bare(S::as_series(self.instruction));
        let read = |l: &L| self.read(l);
        let writes = |flag| self.facts.may_write::<S>(&L::Flag(flag));
        let dir = match op {
            I::Cld => Some(Direction::Forward),
            I::Std => Some(Direction::Backward),
            _ if writes(Flag::Direction) => None,
            _ => Some(self.status.dir),
        };
        let zero = if writes(Flag::Zero) {
            None
        } else {
            self.status.zero
        };
        let carry = match op {
            I::Clc => Some(false),
            I::Stc => Some(true),
            I::Cmc => self.status.carry.map(|b| !b),
            _ if writes(Flag::Carry) => None,
            _ => self.status.carry,
        };
        let mut next = self.row.clone();
        for (l, cell) in self.locations.iter().zip(&mut next) {
            if !self.facts.may_write::<S>(l) {
                continue;
            }
            if matches!(op, I::Loop { .. }) {
                *cell = word(W::CX, read).and_then(|cx| counter(cx.wrapping_sub(1), l));
                continue;
            }
            if let L::Register16(r @ (W::SI | W::DI)) = l
                && let Some(index) = word(*r, read)
                && let Some(value) = scalar_index(op, self.status.dir, index)
            {
                *cell = Some(value);
                continue;
            }
            *cell = written_constant::<S>(self.instruction, self.point, self.facts, l, read);
        }
        for dir in directions(dir) {
            emit(Status { dir, zero, carry }, next.clone());
        }
    }

    pub(super) fn propagate(&self, repeat: Option<Repeat>, mut emit: impl FnMut(Status, Row)) {
        let mut send = |out: Status, mut next: Row| {
            out.install(self.locations, &mut next);
            emit(out, next);
        };
        let Some(plan) = repeat else {
            self.scalar(send);
            return;
        };
        let lengths = plan.lengths();
        if *lengths.end() == 0 {
            // No comparison, accumulator load, index or counter write.
            send(self.status, self.row.clone());
            return;
        }
        let mut finish = |end: Option<Exit>| {
            let flags = end.map_or(
                Flags::Compared {
                    zero: None,
                    carry: None,
                },
                |e| e.flags,
            );
            let mut next = self.row.clone();
            for (l, cell) in self.locations.iter().zip(&mut next) {
                if self.facts.may_write::<S>(l) {
                    *cell = end.and_then(|e| project(e, l));
                }
            }
            self.status.outcomes(flags, |out| send(out, next.clone()));
        };
        if usize::from(lengths.end() - lengths.start()) >= MAX_ALTERNATIVES {
            // Only comparison instructions can have more than one stop.
            // Widen the indices and count but keep the three possible
            // unsigned orderings of the final comparison.
            finish(None);
        } else {
            for n in lengths {
                finish(plan.exit(n));
            }
        }
    }
}

#[cfg(kani)]
mod proofs;
