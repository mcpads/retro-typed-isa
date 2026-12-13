//! Compare external pre-instruction observations with a checked call hook.
//! No instruction execution, trace acquisition or source authentication.
mod data;
mod registers;
mod wide;

pub use data::{DataEvent, Recording};
pub use registers::{NativeRegisters, V30Registers};
pub use wide::{PsxRegisters, Sh2Registers};

use super::*;
use std::fmt::Debug;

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
    /// Absolute stack pointer in the profile word width.
    pub sp: S::Word,
    /// All active bytes below the initial stack boundary, in ascending
    /// address order. Start at SP for V30 and S+1 for native W65C816.
    pub stack: Vec<u8>,
}

/// Architecture-specific observation layout for supported call profiles.
pub trait TraceProfile: CallProfile {
    /// Register width used by both samples and output expectations.
    type Word: Copy + Eq + Debug + Into<u32>;
    /// Require the actual delay context, including any latched destination.
    fn valid_boundary(
        _entry: &Sample<Self>,
        _sample: &Sample<Self>,
        target: Option<&Self::CodeLocation>,
    ) -> bool {
        target.is_none()
    }
    /// Complete register snapshot.
    type Registers: Debug + Clone + Eq;
    /// Check the execution context and expose register views in stable order.
    fn values(
        entry: &Self::AnalysisPoint,
        r: &Self::Registers,
    ) -> Option<Vec<(Self::Location, Self::Word)>>;
    /// Encoded frame for the logical continuation, in ascending address order.
    fn frame(_continuation: &Self::CodeLocation) -> Vec<u8> {
        Vec::new()
    }
    /// Address of the byte pushed at zero-based depth from the initial SP.
    fn stack_byte(_entry: &Sample<Self>, _depth: usize) -> Option<Self::CodeLocation> {
        None
    }
    /// Cross-check the data against the observed source or destination register.
    fn data_matches(
        _ins: &Self::Instruction,
        _before: &Self::Registers,
        _after: &Self::Registers,
        _bytes: &[u8],
    ) -> bool {
        false
    }
    /// Ordered checked assembler instructions.
    fn spans(program: &Self::Program) -> &[InstructionSpan<Self::CodeLocation, Self::Instruction>] {
        Self::instructions(program)
    }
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
    /// Missing or inconsistent logical data observation, by event index.
    #[error("{0:?} data event {1}: {2}")]
    Memory(Run, usize, String),
    /// Initial registers, flags or SP differ.
    #[error("different entry states")]
    Entry,
    /// Invalid, duplicate or undeclared expected output.
    #[error("invalid output expectation for {0}")]
    Output(String),
    /// A register or flag differs at resume.
    #[error("resume {0}: expected {1:#x}, observed {2:#x}")]
    Resume(String, u32, u32),
}

type Snapshot<S> = Vec<(<S as StaticSemantics>::Location, <S as TraceProfile>::Word)>;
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
        expected: &[(S::Location, S::Word)],
    ) -> Result<(), Mismatch> {
        self.compare_with(
            &Options::default(),
            key,
            reference_bytes,
            original,
            hooked,
            expected,
        )
    }

    /// Compare a plan with explicit link and preservation requirements.
    /// Data-bearing plans require separate memory observations.
    pub fn compare_with<K: Hash + Eq>(
        &self,
        options: &Options<'_, S>,
        key: impl Fn(&S::CodeLocation) -> K,
        reference_bytes: impl Fn(&S::Reference) -> Option<Vec<S::CodeLocation>>,
        original: &[Sample<S>],
        hooked: &[Sample<S>],
        expected: &[(S::Location, S::Word)],
    ) -> Result<(), Mismatch> {
        self.compare_recorded(
            options,
            key,
            reference_bytes,
            Recording {
                samples: original,
                data: &[],
            },
            Recording {
                samples: hooked,
                data: &[],
            },
            expected,
        )
    }

    /// Compare recordings of ordinary, stable RAM and the complete register
    /// and stack traces. Every replayed data access must agree with the
    /// original, including its bytes. Payload access is authorized separately.
    pub fn compare_recorded<K: Hash + Eq>(
        &self,
        options: &Options<'_, S>,
        key: impl Fn(&S::CodeLocation) -> K,
        reference_bytes: impl Fn(&S::Reference) -> Option<Vec<S::CodeLocation>>,
        original: Recording<'_, S>,
        hooked: Recording<'_, S>,
        expected: &[(S::Location, S::Word)],
    ) -> Result<(), Mismatch> {
        let plan = self.check_with(options, &key, reference_bytes)?;
        let site = S::instructions(&plan.site);
        let body = S::instructions(&plan.body);
        let (outbound, continuation) = site.split_at(plan.continuation);
        let path: Vec<_> = outbound.iter().chain(body).chain(continuation).collect();
        let before: Vec<_> = plan.displaced.iter().collect();
        let a = self.verify(Run::Original, original.samples, &before, &plan, options)?;
        let b = self.verify(Run::Hooked, hooked.samples, &path, &plan, options)?;
        if original.samples[0].sp != hooked.samples[0].sp
            || original.samples[0].registers != hooked.samples[0].registers
        {
            return Err(Mismatch::Entry);
        }
        self.verify_data(&plan, options, key, &original, &hooked)?;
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
                return Err(Mismatch::Resume(
                    format!("{l:?}"),
                    wanted.into(),
                    actual.into(),
                ));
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
        options: &Options<'_, S>,
    ) -> Result<Snapshot<S>, Mismatch> {
        if samples.len() != path.len() + 1 {
            return Err(Mismatch::Sample(
                run,
                samples.len().min(path.len() + 1),
                format!("expected {} samples, got {}", path.len() + 1, samples.len()),
            ));
        }
        let body = plan.continuation..plan.continuation + S::instructions(&plan.body).len();
        let point = |index: usize| {
            let start = if run == Run::Hooked && body.contains(&index) {
                &self.trampoline
            } else {
                &self.entry
            };
            S::advance(start, path[index].offset).ok_or(Error::Placement)
        };
        let mut stack: Vec<u8> = Vec::new();
        let mut peak = 0;
        let mut previous: Option<Facts<S>> = None;
        let mut prior_values: Vec<(S::Location, S::Word)> = Vec::new();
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
            let sp: u32 = s.sp.into();
            let initial: u32 = samples[0].sp.into();
            if initial.checked_sub(sp).map(|n| n as usize) != Some(stack.len()) {
                return Err(fail(&format!(
                    "expected stack depth {}, got SP {:#06x} from {:#06x}",
                    stack.len(),
                    sp,
                    initial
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
            let slot = previous
                .as_ref()
                .is_some_and(|f| f.control_flow.delay_slot.is_some());
            let target = if slot {
                Some(
                    &samples
                        .get(i + 1)
                        .ok_or_else(|| fail("missing slot successor"))?
                        .pc,
                )
            } else {
                None
            };
            if !S::valid_boundary(&samples[0], s, target) {
                return Err(fail("invalid register or delay state"));
            }
            let values =
                S::values(&self.entry, &s.registers).ok_or_else(|| fail("execution context"))?;
            for (location, value) in options.bindings {
                if !values
                    .iter()
                    .any(|(l, v)| l == location && Into::<u32>::into(*v) == *value)
                {
                    return Err(fail(&format!(
                        "address input {location:?} differs from {value:#x}"
                    )));
                }
            }
            if let Some((location, restored)) = restore.take()
                && !values
                    .iter()
                    .any(|(l, v)| *l == location && Into::<u32>::into(*v) == u32::from(restored))
            {
                return Err(fail(&format!(
                    "expected restored {location:?} = {restored:#x}"
                )));
            }
            if let Some(f) = previous.as_ref() {
                for ((l, v), (_, old)) in values.iter().zip(&prior_values) {
                    // Unknown memory aliases are not permission to change a
                    // register. The admitted forms use exact register views.
                    let now: u32 = (*v).into();
                    let then: u32 = (*old).into();
                    let written = f
                        .location_accesses
                        .iter()
                        .any(|a| a.kind == AccessKind::Write && a.location == *l);
                    if v != old && !written {
                        return Err(fail(&format!(
                            "unexpected change to {l:?} from {then:#x} to {now:#x}"
                        )));
                    }
                    if written {
                        let prior = path[i - 1];
                        let p = point(i - 1)?;
                        let read = |r: &S::Location| {
                            prior_values
                                .iter()
                                .find(|(loc, _)| loc == r)
                                .map(|(_, value)| (*value).into())
                        };
                        if let Some(wanted) = S::constant(&prior.instruction, &p, l, read)
                            && wanted != now
                        {
                            return Err(fail(&format!(
                                "expected {l:?} = {wanted:#x}, observed {now:#x}"
                            )));
                        }
                    }
                }
            }
            let Some(span) = path.get(i) else {
                if !stack.is_empty() || (run == Run::Hooked && peak != plan.stack_peak) {
                    return Err(fail("stack depth"));
                }
                return Ok(values);
            };
            let p = point(i)?;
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
                            stack.splice(
                                ..0,
                                Into::<u32>::into(value).to_le_bytes()[..save.size]
                                    .iter()
                                    .copied(),
                            );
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
