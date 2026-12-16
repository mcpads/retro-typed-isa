//! Distinguish control-flow alternatives until each output has been checked.
use super::{Error, Frame, Origin, RequiredWrites, Violation};
use ::sm83::{ByteRegister as R, Instruction as I, InstructionSemantics, Location, Sm83};
use std::collections::BTreeMap;

/// Output requirements selected when control reaches an instruction.
/// See [super::verify_with_write_arms].
#[derive(Debug, Clone, Copy)]
pub struct WriteArm<'a> {
    /// Unique instruction start. A path may enter just one arm, once.
    pub entry: u16,
    /// Required direct byte stores, exactly once each after selection.
    pub outputs: &'a [(u16, Origin)],
    /// Register origins required at every return or continuation.
    pub registers: &'a [(R, Origin)],
    /// Required HL change since selection, modulo 65536. Omit to ignore HL.
    pub hl_delta: Option<i16>,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct State<'a> {
    pub frame: Frame,
    pub writes: RequiredWrites<'a, u16, Origin>,
    delta: Option<i16>,
}

impl State<'_> {
    pub fn track_hl(&mut self, op: I, facts: &InstructionSemantics) {
        if let Some(previous) = self.delta {
            if let Some(n) = super::frame::hl_step(op) {
                self.delta = Some(previous.wrapping_add(n));
            } else if [R::H, R::L]
                .iter()
                .any(|&r| facts.may_write::<Sm83>(&Location::Register(r)))
            {
                self.delta = None;
            }
        }
    }
}

// None identifies the as-yet unselected path, or an unconditional contract.
// The key set grows only at joins. A loop cannot manufacture new alternatives.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Paths<'a>(BTreeMap<Option<u16>, State<'a>>);

impl<'a> Paths<'a> {
    pub fn new(frame: Frame, writes: RequiredWrites<'a, u16, Origin>) -> Self {
        Self(BTreeMap::from([(
            None,
            State {
                frame,
                writes,
                delta: None,
            },
        )]))
    }

    pub fn common(&self) -> Option<Frame> {
        let mut states = self.0.values();
        let first = states.next()?.frame.clone();
        states.try_fold(first, |result, s| result.join(&s.frame))
    }

    pub fn join(&self, other: &Self) -> Option<Self> {
        let mut joined = self.clone();
        for (&key, incoming) in &other.0 {
            if let Some(state) = joined.0.get_mut(&key) {
                state.frame = state.frame.join(&incoming.frame)?;
                state.writes = state.writes.join(&incoming.writes)?;
                if state.delta != incoming.delta {
                    state.delta = None;
                }
            } else {
                joined.0.insert(key, incoming.clone());
            }
        }
        Some(joined)
    }

    pub fn select(&mut self, arm: &WriteArm<'a>) -> Result<(), Violation> {
        if self.0.len() != 1 {
            return Err(Violation::Frame(arm.entry, "repeated output selection"));
        }
        let mut s = self
            .0
            .remove(&None)
            .ok_or(Violation::Frame(arm.entry, "repeated output selection"))?;
        s.writes = RequiredWrites::new(arm.outputs).map_err(|e| Violation::Write(arm.entry, e))?;
        s.delta = arm.hl_delta.map(|_| 0);
        self.0.insert(Some(arm.entry), s);
        Ok(())
    }

    pub fn before_call(&mut self, pc: u16) -> Result<&mut State<'a>, Violation> {
        let err = Violation::Frame(pc, "call after output selection");
        if self.0.len() != 1 {
            return Err(err);
        }
        self.0.get_mut(&None).ok_or(err)
    }

    pub fn states(&mut self) -> impl Iterator<Item = &mut State<'a>> {
        self.0.values_mut()
    }

    pub fn complete(&self, pc: u16, arms: &[WriteArm<'_>]) -> Result<(), Violation> {
        for (key, state) in &self.0 {
            state
                .writes
                .complete()
                .map_err(|e| Violation::Write(pc, e))?;
            if !arms.is_empty() {
                let arm = arms
                    .iter()
                    .find(|a| Some(a.entry) == *key)
                    .ok_or(Violation::Frame(pc, "missing output selection"))?;
                for &(r, expected) in arm.registers {
                    if state.frame.register(r) != Some(expected) {
                        return Err(Violation::Register(pc, arm.entry, r, expected));
                    }
                }
                if let Some(delta) = arm.hl_delta
                    && state.delta != Some(delta)
                {
                    return Err(Violation::Cursor(pc, arm.entry, delta, state.delta));
                }
            }
        }
        Ok(())
    }
}

pub(super) fn validate(arms: &[WriteArm<'_>], code: &[(u16, I)]) -> Result<(), Error> {
    for (i, arm) in arms.iter().enumerate() {
        if !code.iter().any(|(pc, _)| *pc == arm.entry)
            || arms[..i].iter().any(|a| a.entry == arm.entry)
            || arm
                .registers
                .iter()
                .enumerate()
                .any(|(i, (r, _))| arm.registers[..i].iter().any(|(other, _)| other == r))
        {
            return Err(Error::Declaration("invalid output arm"));
        }
        RequiredWrites::new(arm.outputs)
            .map_err(|_| Error::Declaration("duplicate required output byte"))?;
    }
    Ok(())
}
