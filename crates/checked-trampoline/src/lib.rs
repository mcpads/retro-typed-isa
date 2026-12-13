//! Preflight a direct call, payload, displaced instructions and paired return.
//! The consumer owns code boundaries, memory mapping, stack isolation, entry
//! coverage, interrupts and verification of both writes against the same image.
#![deny(missing_docs)]
mod profiles;
mod relocate;
pub mod trace;
pub use relocate::{Relocatable, relocate};
use std::{collections::HashMap, hash::Hash};
use typed_isa_core::{
    AccessKind, ControlAction, ControlTarget, FlowGraph, LocatedPoint, ProfileSequence,
    StaticSemantics,
};

type Facts<S> = typed_isa_core::InstructionSemantics<
    <S as StaticSemantics>::AnalysisPoint,
    <S as StaticSemantics>::IndirectTarget,
    <S as StaticSemantics>::Boundary,
    <S as StaticSemantics>::Location,
    <S as StaticSemantics>::Reference,
>;

fn plain<S: StaticSemantics>(f: &Facts<S>) -> bool {
    let c = &f.control_flow;
    matches!(c.action, ControlAction::Continue)
        && c.fallthrough.is_some()
        && c.delay_slot.is_none()
        && !S::invalidates_fallthrough_profile(&f.location_accesses)
}

/// Reason for refusing a plan.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Truncated, noncanonical or unsupported instruction.
    #[error("invalid instruction at byte {0}")]
    Decode(usize),
    /// Unsupported relocation or changed static effect.
    #[error("cannot preserve instruction at new placement")]
    Relocation,
    /// Unavailable linkage, placement, profile or assembler output.
    #[error("invalid placement or linkage")]
    Placement,
    /// Missing space in the source or destination window.
    #[error("insufficient code space")]
    Capacity,
    /// Unbalanced or mismatched register saves.
    #[error("mismatched stack at payload index {0}")]
    Stack(usize),
    /// More scratch stack required than authorized.
    #[error("requires {0} scratch stack bytes")]
    Budget(usize),
    /// An unsaved live write outside declared outputs.
    #[error("live clobber at payload index {0}: {1}")]
    Live(usize, String),
    /// An overlapping region, resume point, known entry or reference.
    #[error("overlapping or unresolved placement, entry or reference")]
    Overlap,
    /// A retained edge or instruction conflicts with the hook.
    #[error(transparent)]
    Incoming(#[from] checked_replacement::CheckError),
}

/// Matched direct call, return, single-byte padding and frame size.
pub struct Link<I> {
    call: I,
    ret: I,
    nop: I,
    frame: usize,
}
/// Register save or restore in the permitted payload language.
pub struct Save<L> {
    push: bool,
    location: L,
    size: usize,
}

/// Architecture rules for direct calls with a scratch stack.
pub trait CallProfile: Relocatable {
    /// Checked assembler output, usable with the profile's final write verifier.
    type Program;
    /// Advance without crossing the current code bank or segment.
    fn advance(p: &Self::AnalysisPoint, n: usize) -> Option<Self::AnalysisPoint>;
    /// Matched linkage in compatible contexts.
    fn link(p: &Self::AnalysisPoint, t: &Self::AnalysisPoint) -> Option<Link<Self::Instruction>>;
    /// Identify a whole register push or pull.
    fn stack(i: &Self::Instruction, p: &Self::AnalysisPoint) -> Option<Save<Self::Location>>;
    /// Stack pointer or scratch storage during a save or restore.
    fn scratch(l: &Self::Location) -> bool;
    /// Lower a typed sequence through checked assembly.
    fn assemble(p: &Self::AnalysisPoint, code: &[Self::Instruction]) -> Option<Self::Program>;
}

/// Immutable inputs for one call hook. Verify full retained instruction
/// extents are outside both windows before supplying start-only inventories.
pub struct Hook<'a, S: CallProfile> {
    /// First displaced instruction.
    pub entry: S::AnalysisPoint,
    /// First byte of caller-owned executable scratch space.
    pub trampoline: S::AnalysisPoint,
    /// Exact whole instructions displaced by the call and optional padding.
    pub original: &'a [u8],
    /// Original bytes available at the trampoline.
    pub free: &'a [u8],
    /// Register operations and matched saves before replay.
    pub payload: &'a [S::Instruction],
    /// Exact register or flag writes intentionally allowed to change replay
    /// inputs or observable results. Empty for preservation.
    pub outputs: &'a [S::Location],
    /// Available disjoint writable scratch bytes including the return frame.
    pub stack_budget: usize,
    /// Independently known entries.
    pub entries: &'a [S::AnalysisPoint],
    /// Other declared code with known references and incoming edges.
    pub retained: &'a [&'a ProfileSequence<S>],
}

/// Pair both assemblies and their original slices in one final write plan.
pub struct Plan<'a, S: CallProfile> {
    /// Call and optional NOPs.
    pub site: S::Program,
    /// Payload, replay and paired return.
    pub body: S::Program,
    /// Expected bytes at the call.
    pub original: &'a [u8],
    /// Expected bytes at the body, trimmed to its actual length.
    pub displaced_free: &'a [u8],
    /// Continuation after padding.
    pub resume: S::AnalysisPoint,
    /// Maximum additional stack depth, in bytes.
    pub stack_peak: usize,
}

impl<'a, S: CallProfile> Hook<'a, S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Check both windows using a stable physical byte key including mirrors.
    /// Map each reference to every addressed code-space byte, an empty vector
    /// for a separate space, or None if unresolved.
    pub fn check<K: Hash + Eq>(
        &self,
        key: impl Fn(&S::CodeLocation) -> K,
        reference_bytes: impl Fn(&S::Reference) -> Option<Vec<S::CodeLocation>>,
    ) -> Result<Plan<'a, S>, Error> {
        let Link {
            call,
            ret,
            nop,
            frame,
        } = S::link(&self.entry, &self.trampoline).ok_or(Error::Placement)?;
        let at = |n| S::advance(&self.entry, n).ok_or(Error::Placement);
        let body_at = |n| S::advance(&self.trampoline, n).ok_or(Error::Placement);
        let resume = at(self.original.len())?;
        let call_len = Self::size(&call, &self.entry)?;
        if self.original.len() < call_len {
            return Err(Error::Capacity);
        }
        let link = S::semantics(&call, &self.entry)
            .map_err(|_| Error::Placement)?
            .control_flow;
        let continuation = at(call_len)?;
        let ControlAction::LinkedTransfer {
            target: ControlTarget::Direct(target),
            return_site,
        } = link.action
        else {
            return Err(Error::Placement);
        };
        if link.delay_slot.is_some() || target != self.trampoline || return_site != continuation {
            return Err(Error::Placement);
        }
        let mut site = vec![call];
        site.resize(1 + self.original.len() - call_len, nop);
        let mut code = Vec::new();

        let mut n = 0;
        while n < self.original.len() {
            let loc = at(n)?.code_location();
            let d = S::decode_one(&self.original[n..], &loc).map_err(|_| Error::Decode(n))?;
            if S::encode_one(d.instruction(), &loc).ok().as_ref() != Some(d.source()) {
                return Err(Error::Decode(n));
            }

            n += d.source().len().get();
            code.push((loc, d.into_instruction()));
        }
        let graph =
            FlowGraph::<S>::propagate(&code, self.entry.clone()).map_err(|_| Error::Relocation)?;
        let (mut len, peak) = self.check_payload(frame, &graph)?;
        let mut body = self.payload.to_vec();
        let mut offset = 0;
        for (_, ins) in &code {
            let moved = relocate::<S>(ins, &at(offset)?, &body_at(len)?)?;
            len += moved.bytes.len().get();
            offset += moved.bytes.len().get();
            body.push(moved.instruction);
        }
        let end = body_at(len)?;
        let flow = S::semantics(&ret, &end)
            .map_err(|_| Error::Placement)?
            .control_flow;
        if !matches!(flow.action, ControlAction::Return { .. })
            || flow.delay_slot.is_some()
            || flow.fallthrough.is_some()
        {
            return Err(Error::Placement);
        }
        len += Self::size(&ret, &end)?;
        body_at(len)?;
        body.push(ret);
        let displaced_free = self.free.get(..len).ok_or(Error::Capacity)?;
        self.check_windows(len, &resume, key, reference_bytes)?;
        Ok(Plan {
            site: S::assemble(&self.entry, &site).ok_or(Error::Placement)?,
            body: S::assemble(&self.trampoline, &body).ok_or(Error::Placement)?,
            original: self.original,
            displaced_free,
            resume,
            stack_peak: peak,
        })
    }

    fn size(i: &S::Instruction, p: &S::AnalysisPoint) -> Result<usize, Error> {
        S::encode_one(i, &p.code_location())
            .map(|b| b.len().get())
            .map_err(|_| Error::Placement)
    }

    fn check_payload(&self, frame: usize, graph: &FlowGraph<S>) -> Result<(usize, usize), Error> {
        let body_at = |n| S::advance(&self.trampoline, n).ok_or(Error::Placement);
        let mut depth = frame;
        let mut peak = frame;
        let mut stack = Vec::new();
        let mut len = 0;
        for (index, i) in self.payload.iter().enumerate() {
            let p = body_at(len)?;
            len += Self::size(i, &p)?;
            let facts = S::semantics(i, &p).map_err(|_| Error::Placement)?;
            if !plain::<S>(&facts) || facts.control_flow.fallthrough != Some(body_at(len)?) {
                return Err(Error::Placement);
            }
            let save = S::stack(i, &p);
            if let Some(s) = &save {
                if s.push {
                    stack.push((s.location.clone(), s.size));
                    depth += s.size;
                    peak = peak.max(depth);
                } else {
                    if stack.pop() != Some((s.location.clone(), s.size)) {
                        return Err(Error::Stack(index));
                    }
                    depth -= s.size;
                }
            } else {
                relocate::<S>(i, &p, &p)?;
            }
            for a in facts
                .location_accesses
                .iter()
                .filter(|a| a.kind == AccessKind::Write)
            {
                let l = &a.location;
                if save
                    .as_ref()
                    .is_some_and(|s| S::scratch(l) || (!s.push && s.location == *l))
                    || stack.iter().any(|(r, _)| r == l)
                    || self.outputs.contains(l)
                {
                    continue;
                }
                if graph.live_in(l, |_| true)[0] {
                    return Err(Error::Live(index, format!("{l:?}")));
                }
            }
        }
        if !stack.is_empty() {
            return Err(Error::Stack(self.payload.len()));
        }
        if peak > self.stack_budget {
            return Err(Error::Budget(peak));
        }
        Ok((len, peak))
    }

    fn check_windows<K: Hash + Eq>(
        &self,
        len: usize,
        resume: &S::AnalysisPoint,
        key: impl Fn(&S::CodeLocation) -> K,
        reference_bytes: impl Fn(&S::Reference) -> Option<Vec<S::CodeLocation>>,
    ) -> Result<(), Error> {
        let mut occupied = HashMap::new();
        for (start, count) in [(&self.entry, self.original.len()), (&self.trampoline, len)] {
            for off in 0..count {
                let p = S::advance(start, off).ok_or(Error::Placement)?;
                if occupied
                    .insert(key(&p.code_location()), occupied.len())
                    .is_some()
                {
                    return Err(Error::Overlap);
                }
            }
        }
        let lookup = |loc: &S::CodeLocation| occupied.get(&key(loc)).copied();
        if lookup(&resume.code_location()).is_some()
            || self
                .entries
                .iter()
                .any(|p| p != &self.entry && lookup(&p.code_location()).is_some())
        {
            return Err(Error::Overlap);
        }
        for (index, seq) in self.retained.iter().enumerate() {
            checked_replacement::check_incoming::<S>(seq, index, &self.entry, &lookup)?;
            for (_, r) in seq.static_references() {
                if reference_bytes(&r.target)
                    .ok_or(Error::Overlap)?
                    .iter()
                    .any(|a| lookup(a).is_some())
                {
                    return Err(Error::Overlap);
                }
            }
        }
        Ok(())
    }
}
