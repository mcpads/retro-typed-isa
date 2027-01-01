//! A finite partition of the accumulator at the entry to a byte test.

use super::{Frame, Origin, Proof};
use ::sm83::{AluOperation, ByteRegister, Condition, Instruction as I, Sm83};
use std::{collections::BTreeMap, ops::Range};
use typed_isa_core::{ControlAction, ControlTarget, StaticSemantics};

/// An invalid instruction interval or a counterexample to the declared routing.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum GuardError {
    /// The interval, operand origin or instruction cannot support this proof.
    #[error("SM83 at {0:#06X}: {1}")]
    Invalid(u16, &'static str),
    /// A particular accumulator byte reached a different first exit.
    #[error("SM83 at {0:#06X}: input {1:#04X} expected {2:#06X}, reached {3:#06X}")]
    Route(u16, u8, u16, u16),
    /// A high/low byte decision sent the given word to a different first exit.
    #[error("SM83 at {0:#06X}: word {1:#06X} expected {2:#06X}, reached {3:#06X}")]
    WordRoute(u16, u16, u16, u16),
    /// An input byte produced the wrong value at the named store.
    #[error("SM83 at {0:#06X}: input {1:#04X} expected {2:#04X}, stored {3:#04X}")]
    MappedByte(u16, u8, u8, u8),
}

/// One original instruction and the frame shared by its arrivals.
/// See [Proof::instructions] for the interval guarantees.
#[derive(Debug, Clone, Copy)]
pub struct Step<'a> {
    /// Start address in the checked inventory.
    pub pc: u16,
    /// Original instruction, including conditional returns.
    pub instruction: I,
    /// Facts just before the instruction.
    pub frame: &'a Frame,
}

impl Step<'_> {
    /// Direct JR or JP destination, independent of the branch condition.
    /// Calls, returns and fallthrough have no such target.
    pub fn branch_target(&self) -> Option<u16> {
        match self.instruction {
            I::Jump(_) | I::JumpIf(..) | I::JumpRelative(_) | I::JumpRelativeIf(..) => {
                target(self.pc, &self.instruction)
            }
            _ => None,
        }
    }
}

pub(super) fn target(pc: u16, op: &I) -> Option<u16> {
    match Sm83::semantics(op, &pc).unwrap().control_flow.action {
        ControlAction::Transfer {
            target: ControlTarget::Direct(t),
        } => Some(t),
        _ => None,
    }
}

pub(super) fn taken(condition: Condition, a: u8, operand: u8) -> bool {
    match condition {
        Condition::Nz => a != operand,
        Condition::Z => a == operand,
        Condition::Nc => a >= operand,
        Condition::C => a < operand,
    }
}

impl Proof {
    /// Borrow a contiguous, single-entry interval for a caller-defined check.
    /// Validate the entire interval before yielding any instructions, even if
    /// the caller only inspects the first one. A continuation is not code.
    ///
    /// The order is by address. An internal jump can skip or revisit steps.
    /// The caller must account for those edges and check the exits.
    pub fn instructions(
        &self,
        interval: Range<u16>,
    ) -> Result<impl DoubleEndedIterator<Item = Step<'_>>, GuardError> {
        self.verify_single_entry(interval.clone())?;
        Ok(self.before.range(interval).map(|(&pc, (frame, op))| Step {
            pc,
            instruction: op.expect("single-entry interval contains only instructions"),
            frame,
        }))
    }

    /// A prefix begins at routine entry, with no predecessors even for
    /// its first instruction. Internal loops are still permitted.
    #[cfg(feature = "sm83")]
    pub(super) fn verify_entry_prefix(&self, interval: Range<u16>) -> Result<(), GuardError> {
        use GuardError::Invalid;
        if interval.start != self.entry {
            return Err(Invalid(interval.start, "expected the routine entry"));
        }
        self.verify_single_entry(interval)?;
        for (&pc, (_, op)) in &self.before {
            let Some(op) = op else { continue };
            let flow = Sm83::semantics(op, &pc).unwrap().control_flow;
            // Calls in a checked frame always resume at their return site.
            if flow.fallthrough == Some(self.entry)
                || matches!(flow.action,
                    ControlAction::Transfer { target: ControlTarget::Direct(t) }
                    | ControlAction::LinkedTransfer { return_site: t, .. } if t == self.entry)
            {
                return Err(Invalid(pc, "re-entry into routine prefix"));
            }
        }
        Ok(())
    }

    /// Require a contiguous instruction interval whose only entry from
    /// outside is its first instruction. This also checks a group of
    /// consecutive tests and their success path for bypasses.
    pub fn verify_single_entry(&self, interval: Range<u16>) -> Result<(), GuardError> {
        use GuardError::Invalid;
        let start = interval.start;
        if start >= interval.end {
            return Err(Invalid(interval.end, "invalid interval boundary"));
        }
        let interior = |pc| start < pc && pc < interval.end;
        if interior(self.entry) {
            return Err(Invalid(self.entry, "entry inside interval"));
        }
        for (&pc, (_, op)) in &self.before {
            if !interval.contains(&pc)
                && op
                    .as_ref()
                    .and_then(|i| target(pc, i))
                    .is_some_and(interior)
            {
                return Err(Invalid(pc, "branch into interval"));
            }
        }

        let mut next = start;
        for (&pc, (_, op)) in self.before.range(interval.clone()) {
            if pc != next {
                return Err(Invalid(next, "gap in interval"));
            }
            // Frame verification already excludes wrapping and overlaps.
            let op = op.ok_or(Invalid(pc, "continuation inside interval"))?;
            next = pc + op.encoded_len() as u16;
        }
        if next != interval.end {
            return Err(Invalid(next, "incomplete interval"));
        }
        Ok(())
    }

    /// Check the first exit PC for every possible value of A from `input`.
    ///
    /// The half-open interval has one entry and no internal back edges.
    /// It accepts CP immediate, JR, JP, NOP, 16-bit INC/DEC and register
    /// copies that leave A intact. A conditional jump needs a unique CP
    /// inside this interval. This checks neither which bytes occur in
    /// practice nor what happens after control leaves the interval.
    pub fn verify_byte_routes(
        &self,
        interval: Range<u16>,
        input: Origin,
        expected: impl Fn(u8) -> u16,
    ) -> Result<(), GuardError> {
        use GuardError::{Invalid, Route};
        let steps = self.instructions(interval.clone())?;
        let start = interval.start;
        if self.before(start).and_then(|f| f.register(ByteRegister::A)) != Some(input) {
            return Err(Invalid(start, "unexpected accumulator origin"));
        }
        let mut pending = BTreeMap::from([(start, (0..=u8::MAX).collect::<Vec<_>>())]);
        for step in steps {
            let (pc, op, frame) = (step.pc, step.instruction, step.frame);
            let next = pc + op.encoded_len() as u16;
            let test = match op {
                I::JumpIf(cc, _) | I::JumpRelativeIf(cc, _) => {
                    let Some(Origin::FlagWrite(cmp)) = frame.flags() else {
                        return Err(Invalid(pc, "ambiguous comparison flags"));
                    };
                    let Some((_, Some(I::AluImmediate(AluOperation::Cp, n)))) =
                        self.before.get(&cmp)
                    else {
                        return Err(Invalid(pc, "expected immediate comparison"));
                    };
                    if !(start..pc).contains(&cmp) {
                        return Err(Invalid(pc, "comparison outside byte test"));
                    }
                    Some((cc, *n))
                }
                I::Jump(_)
                | I::JumpRelative(_)
                | I::Nop
                | I::AluImmediate(AluOperation::Cp, _)
                | I::Increment16(_)
                | I::Decrement16(_) => None,
                I::Load8(dst, src)
                    if dst.register().is_some_and(|r| r != ByteRegister::A)
                        && src.register().is_some() =>
                {
                    None
                }
                _ => return Err(Invalid(pc, "unsupported byte test instruction")),
            };
            let branch = step.branch_target();
            if branch.is_some_and(|t| interval.contains(&t) && t <= pc) {
                return Err(Invalid(pc, "back edge inside byte test"));
            }
            for a in pending.remove(&pc).unwrap_or_default() {
                let dest = branch
                    .filter(|_| test.is_none_or(|(cc, n)| taken(cc, a, n)))
                    .unwrap_or(next);
                if interval.contains(&dest) {
                    pending.entry(dest).or_default().push(a);
                } else {
                    let want = expected(a);
                    if dest != want {
                        return Err(Route(pc, a, want, dest));
                    }
                }
            }
        }
        Ok(())
    }
}
