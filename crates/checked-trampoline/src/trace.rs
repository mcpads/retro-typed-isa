//! Compare external pre-instruction observations with a checked call hook.
//! No instruction execution, trace acquisition or source authentication.
use super::*;
use std::fmt::Debug;
use typed_isa_core::InstructionSpan;
mod registers;
pub use registers::{NativeRegisters, V30Registers};

/// One observation immediately before execution. End each trace with one
/// additional observation at resume, with empty instruction bytes.
#[derive(Clone, Debug)]
pub struct Sample<S: TraceProfile> {
    /// Architectural PC including the bank or segment.
    pub pc: S::CodeLocation,
    /// Exact instruction bytes read from the observed machine.
    pub bytes: Vec<u8>,
    /// Registers and flags observed at this boundary.
    pub registers: S::Registers,
    /// Absolute 16-bit stack pointer.
    pub sp: u16,
    /// All active bytes below the initial stack boundary, in ascending
    /// address order. Start at SP for V30 and S+1 for native W65C816.
    pub stack: Vec<u8>,
}

/// Architecture-specific observation layout for supported call profiles.
pub trait TraceProfile: CallProfile {
    /// Complete non-PC and non-SP register snapshot.
    type Registers: Debug + Clone + Eq;
    /// Check the execution context and expose register views in stable order.
    fn values(
        entry: &Self::AnalysisPoint,
        r: &Self::Registers,
    ) -> Option<Vec<(Self::Location, u16)>>;
    /// Encoded frame for the logical continuation, in ascending address order.
    fn frame(continuation: &Self::CodeLocation) -> Vec<u8>;
    /// Ordered checked assembler instructions.
    fn spans(program: &Self::Program) -> &[InstructionSpan<Self::CodeLocation, Self::Instruction>];
}

/// The two recordings are independently checked before comparing results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    /// Execution of the original bytes.
    Original,
    /// Execution through the trampoline.
    Hooked,
}

/// First failed observation or prerequisite.
#[derive(Debug, thiserror::Error)]
pub enum Mismatch {
    /// Static preflight failed.
    #[error(transparent)]
    Static(#[from] Error),
    /// Missing, extra or divergent observation.
    #[error("{0:?} sample {1}: {2}")]
    Sample(Run, usize, String),
    /// Initial registers, flags or SP differ.
    #[error("different entry states")]
    Entry,
    /// Invalid, duplicate or undeclared expected output.
    #[error("invalid output expectation for {0}")]
    Output(String),
    /// A register or flag differs at resume.
    #[error("resume {0}: expected {1:#x}, observed {2:#x}")]
    Resume(String, u16, u16),
}

type Span<S> = InstructionSpan<
    <S as typed_isa_core::TypedIsa>::CodeLocation,
    <S as typed_isa_core::TypedIsa>::Instruction,
>;

impl<S: TraceProfile> Hook<'_, S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Repeat static admission with the same mapping as [Hook::check]. Require
    /// one observation per instruction plus resume. Every expected output
    /// must be explicitly authorized by the hook. Other resume values must
    /// match the original run, including authorized but unspecified outputs.
    pub fn compare<K: Hash + Eq>(
        &self,
        key: impl Fn(&S::CodeLocation) -> K,
        reference_bytes: impl Fn(&S::Reference) -> Option<Vec<S::CodeLocation>>,
        original: &[Sample<S>],
        hooked: &[Sample<S>],
        expected: &[(S::Location, u16)],
    ) -> Result<(), Mismatch> {
        let plan = self.check(key, reference_bytes)?;
        let site = S::spans(&plan.site);
        let body = S::spans(&plan.body);
        let mut before = Vec::new();
        let mut offset = 0;
        while offset < self.original.len() {
            let location = S::advance(&self.entry, offset)
                .ok_or(Error::Placement)?
                .code_location();
            let d = S::decode_one(&self.original[offset..], &location)
                .map_err(|_| Error::Decode(offset))?;
            let bytes = d.source().clone();
            let len = bytes.len().get();
            before.push(InstructionSpan {
                offset,
                location,
                bytes,
                instruction: d.into_instruction(),
            });
            offset += len;
        }
        let (call, padding) = site.split_first().ok_or(Error::Placement)?;
        let path: Vec<_> = std::iter::once(call).chain(body).chain(padding).collect();
        let a = self.verify(
            Run::Original,
            original,
            &before.iter().collect::<Vec<_>>(),
            &plan,
        )?;
        let b = self.verify(Run::Hooked, hooked, &path, &plan)?;
        if original[0].sp != hooked[0].sp || original[0].registers != hooked[0].registers {
            return Err(Mismatch::Entry);
        }
        for (i, (l, _)) in expected.iter().enumerate() {
            if !self.outputs.contains(l)
                || expected[..i].iter().any(|(r, _)| r == l)
                || !a.iter().any(|(r, _)| r == l)
            {
                return Err(Mismatch::Output(format!("{l:?}")));
            }
        }
        for ((l, baseline), (_, actual)) in a.into_iter().zip(b) {
            let wanted = expected
                .iter()
                .find(|(r, _)| *r == l)
                .map_or(baseline, |(_, v)| *v);
            if actual != wanted {
                return Err(Mismatch::Resume(format!("{l:?}"), wanted, actual));
            }
        }
        Ok(())
    }

    fn verify(
        &self,
        run: Run,
        samples: &[Sample<S>],
        path: &[&Span<S>],
        plan: &Plan<'_, S>,
    ) -> Result<Vec<(S::Location, u16)>, Mismatch> {
        if samples.len() != path.len() + 1 {
            return Err(Mismatch::Sample(
                run,
                samples.len().min(path.len() + 1),
                format!("expected {} samples, got {}", path.len() + 1, samples.len()),
            ));
        }
        let mut stack: Vec<u8> = Vec::new();
        let mut peak = 0;
        let mut previous: Option<Facts<S>> = None;
        let mut prior_values = Vec::new();
        let mut restore: Option<(S::Location, u16)> = None;
        for (i, s) in samples.iter().enumerate() {
            let fail = |reason: &str| Mismatch::Sample(run, i, reason.into());
            let (pc, bytes) = path
                .get(i)
                .map_or((plan.resume.code_location(), &[][..]), |span| {
                    (span.location.clone(), span.bytes.as_slice())
                });
            if s.pc != pc {
                return Err(fail(&format!("expected PC {pc:?}, got {:?}", s.pc)));
            }
            if s.bytes != bytes {
                return Err(fail(&format!(
                    "expected instruction {bytes:02x?}, got {:02x?}",
                    s.bytes
                )));
            }
            if usize::from(s.sp) + stack.len() != usize::from(samples[0].sp) {
                return Err(fail(&format!(
                    "expected stack depth {}, got SP {:#06x} from {:#06x}",
                    stack.len(),
                    s.sp,
                    samples[0].sp
                )));
            }
            if s.stack != stack {
                let offset = stack
                    .iter()
                    .zip(&s.stack)
                    .take_while(|(x, y)| x == y)
                    .count();
                return Err(fail(&format!("active stack differs at byte {offset}")));
            }
            let values =
                S::values(&self.entry, &s.registers).ok_or_else(|| fail("execution context"))?;
            if let Some((location, restored)) = restore.take()
                && !values.iter().any(|(l, v)| *l == location && *v == restored)
            {
                return Err(fail(&format!(
                    "expected restored {location:?} = {restored:#x}"
                )));
            }
            if let Some(f) = previous.as_ref() {
                for ((l, v), (_, old)) in values.iter().zip(&prior_values) {
                    // Unknown memory aliases are not permission to change a
                    // register. The admitted forms use exact register views.
                    if v != old
                        && !f
                            .location_accesses
                            .iter()
                            .any(|a| a.kind == AccessKind::Write && a.location == *l)
                    {
                        return Err(fail(&format!(
                            "unexpected change to {l:?} from {old:#x} to {v:#x}"
                        )));
                    }
                }
            }
            let Some(span) = path.get(i) else {
                if !stack.is_empty() || (run == Run::Hooked && peak != plan.stack_peak) {
                    return Err(fail("stack depth"));
                }
                return Ok(values);
            };
            let start = if run == Run::Hooked && i > 0 && i <= S::spans(&plan.body).len() {
                &self.trampoline
            } else {
                &self.entry
            };
            let p = S::advance(start, span.offset).ok_or(Error::Placement)?;
            let facts = S::semantics(&span.instruction, &p).map_err(|_| Error::Placement)?;
            match &facts.control_flow.action {
                ControlAction::LinkedTransfer { return_site, .. } => {
                    stack = S::frame(&return_site.code_location())
                }
                ControlAction::Return { .. } => stack.clear(),
                _ => {
                    if let Some(save) = S::stack(&span.instruction, &p) {
                        let value = values
                            .iter()
                            .find(|(l, _)| *l == save.location)
                            .ok_or(Error::Placement)?
                            .1;
                        if save.push {
                            stack.splice(..0, value.to_le_bytes()[..save.size].iter().copied());
                        } else {
                            let restored = stack.get(..save.size).ok_or(Error::Placement)?;
                            let word = match restored {
                                [lo] => u16::from(*lo),
                                [lo, hi] => u16::from_le_bytes([*lo, *hi]),
                                _ => return Err(Error::Placement.into()),
                            };
                            restore = Some((save.location, word));
                            stack.drain(..save.size);
                        }
                    }
                }
            }
            peak = peak.max(stack.len());
            previous = Some(facts);
            prior_values = values;
        }
        Err(Error::Placement.into())
    }
}
