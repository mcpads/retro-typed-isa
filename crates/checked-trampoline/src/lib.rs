//! Preflight a call or detour, payload, displaced instructions and return.
//! The consumer owns code boundaries, memory mapping, stack isolation, entry
//! coverage, interrupts and verification of both writes against the same image.
#![deny(missing_docs)]
mod call;
mod delayed;
mod options;
mod profiles;
#[cfg(kani)]
mod proofs;
mod relocate;
pub mod trace;
mod transfer;
mod windows;
mod writes;

pub use call::{
    DelayedCall, DelayedJump, check_delayed_call, check_sh2_literal_call, check_sh2_literal_jump,
};
pub use options::{DataAccess, LinkMode, Memory, Options};
pub use relocate::{Relocatable, relocate};
pub use writes::{HookWrites, ProgramSource};

use program_analysis::RegisterProfile;
use std::hash::Hash;
use typed_isa_core::{
    AccessKind, ControlAction, ControlTarget, FlowGraph, InstructionSpan, LocatedPoint,
    ProfileSequence, StaticSemantics, StorageRelation,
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
    /// The write owner is blank or a window has no continuous image mapping.
    #[error("missing owner or invalid image mapping for hook")]
    Image,
    /// An overlapping region, resume point, known entry or reference.
    #[error("overlapping or unresolved placement, entry or reference")]
    Overlap,
    /// Unproved or unsafe use of a link or temporary register.
    #[error("invalid link or scratch register contract")]
    Link,
    /// A delayed result or control transfer could cross the entry boundary.
    #[error("unsafe preceding instruction or pending result")]
    Boundary,
    /// A register output aliases a preservation requirement.
    #[error("output conflicts with preserved register {0}")]
    Protected(String),
    /// Invalid, repeated or unstable address input.
    #[error("invalid address input at binding {0}")]
    Binding(usize),
    /// A direct body reference is unresolved or lacks a byte grant.
    #[error("unapproved data access at body instruction {0}")]
    Memory(usize),
    /// A retained edge or instruction conflicts with the hook.
    #[error(transparent)]
    Incoming(#[from] checked_replacement::CheckError),
}

/// Matched direct call, return, typed padding and stack frame size.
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

/// Architecture rules for checked calls or paired branches.
pub trait CallProfile: Relocatable + RegisterProfile {
    /// Checked assembler output, usable with the profile's final write verifier.
    type Program;
    /// Advance without crossing the current code bank or segment.
    fn advance(p: &Self::AnalysisPoint, n: usize) -> Option<Self::AnalysisPoint>;
    /// Matched linkage in compatible contexts.
    fn link(p: &Self::AnalysisPoint, t: &Self::AnalysisPoint) -> Option<Link<Self::Instruction>>;
    /// The architectural link register for delayed profiles.
    fn link_register() -> Option<Self::Location> {
        None
    }
    /// A direct, non-linking branch on a delayed profile.
    fn jump(_from: &Self::AnalysisPoint, _to: &Self::AnalysisPoint) -> Option<Self::Instruction> {
        None
    }
    /// Matched register-only save and restore around a linked transfer.
    fn save_link(_scratch: &Self::Location) -> Option<(Self::Instruction, Self::Instruction)> {
        None
    }
    /// A register used directly as an indirect destination.
    fn register_target(_target: &Self::IndirectTarget) -> Option<Self::Location> {
        None
    }
    /// A proven target setup and linked transfer through an authorized
    /// register. The caller supplies the mandatory NOP separately.
    fn call_via(
        _origin: &Self::AnalysisPoint,
        _target: &Self::AnalysisPoint,
        _scratch: &Self::Location,
    ) -> Result<Vec<Self::Instruction>, Error> {
        Err(Error::Link)
    }
    /// Whether an indirect jump consumes the selected link as a return.
    fn link_jump(_target: &Self::IndirectTarget) -> bool {
        false
    }
    /// Check an explicitly supplied immediate predecessor of a delayed site
    /// and report its position and effects, including literal references.
    fn check_preceding(
        _entry: &Self::AnalysisPoint,
        _bytes: &[u8],
    ) -> Result<(Self::AnalysisPoint, Facts<Self>), Error> {
        Err(Error::Boundary)
    }
    /// Reject possible incoming load delays in a start-only inventory.
    fn pending_edge(_facts: &Facts<Self>) -> bool {
        false
    }
    /// Whether this location describes a memory operation.
    fn memory(l: &Self::Location) -> bool;
    /// Whether this location and value can serve as a fixed address input.
    fn valid_binding(_l: &Self::Location, _value: u32) -> bool {
        false
    }
    /// Resolve a symbolic data access with invariant address inputs.
    fn bound_reference(
        _l: &Self::Location,
        _bindings: &[(Self::Location, u32)],
    ) -> Option<Self::Reference> {
        None
    }
    /// Require a complete, ordered byte projection of a direct data reference.
    fn mapping_matches(
        reference: &Self::Reference,
        addresses: &[Self::CodeLocation],
        bindings: &[(Self::Location, u32)],
    ) -> bool;
    /// Exact bytes emitted by the checked assembler.
    fn program_bytes(program: &Self::Program) -> &[u8];
    /// Ordered output spans of the checked assembler.
    fn instructions(
        program: &Self::Program,
    ) -> &[InstructionSpan<Self::CodeLocation, Self::Instruction>];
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
    /// Outbound transfer, optional link save/restore, slot and padding.
    pub site: S::Program,
    /// Payload, replay and paired return.
    pub body: S::Program,
    /// Canonical instruction spans at their original locations.
    pub displaced: Vec<InstructionSpan<S::CodeLocation, S::Instruction>>,
    /// Expected bytes at the call.
    pub original: &'a [u8],
    /// Expected bytes at the body, trimmed to its actual length.
    pub displaced_free: &'a [u8],
    /// Continuation after padding.
    pub resume: S::AnalysisPoint,
    /// Index of the first site instruction executed after returning. A
    /// value equal to the site instruction count means immediate resume.
    pub continuation: usize,
    /// Mapped data reads and writes in execution order, excluding the stack.
    pub accesses: Vec<DataAccess<S::CodeLocation>>,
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
        self.check_with(&Options::default(), key, reference_bytes)
    }

    /// Check with explicit preservation, predecessor and data permissions.
    /// See [Self::check] for the address mapping contract. The site must be
    /// a whole independent block with no unreported delayed arrival.
    pub fn check_with<K: Hash + Eq>(
        &self,
        options: &Options<'_, S>,
        key: impl Fn(&S::CodeLocation) -> K,
        reference_bytes: impl Fn(&S::Reference) -> Option<Vec<S::CodeLocation>>,
    ) -> Result<Plan<'a, S>, Error> {
        let at = |n| S::advance(&self.entry, n).ok_or(Error::Placement);
        let body_at = |n| S::advance(&self.trampoline, n).ok_or(Error::Placement);
        let resume = at(self.original.len())?;
        for l in options.preserve {
            if !S::tracks(l)
                || self
                    .outputs
                    .iter()
                    .any(|r| S::storage_relation(r, l) != StorageRelation::Disjoint)
            {
                return Err(Error::Protected(format!("{l:?}")));
            }
        }
        for (i, (l, value)) in options.bindings.iter().enumerate() {
            if !S::valid_binding(l, *value)
                || options.bindings[..i].iter().any(|(prev, _)| prev == l)
            {
                return Err(Error::Binding(i));
            }
        }
        let route = self.route(options)?;
        let mut displaced = Vec::new();

        let mut n = 0;
        while n < self.original.len() {
            let loc = at(n)?.code_location();
            let input = &self.original[n..];
            let (instruction, bytes) = S::with_decoded(input, &loc, |op, source| {
                let bytes = S::encode_one(&op, &loc).ok()?;
                (bytes.as_slice() == source && input.starts_with(source)).then_some((op, bytes))
            })
            .ok()
            .flatten()
            .ok_or(Error::Decode(n))?;
            let offset = n;
            n += bytes.len().get();
            displaced.push(InstructionSpan {
                offset,
                location: loc,
                bytes,
                instruction,
            });
        }
        let code: Vec<_> = displaced
            .iter()
            .map(|s| (s.location.clone(), s.instruction.clone()))
            .collect();
        let graph =
            FlowGraph::<S>::propagate(&code, self.entry.clone()).map_err(|_| Error::Relocation)?;
        let (mut len, peak) = self.check_payload(route.frame, &graph, options.preserve)?;
        for reserved in &route.reserved {
            if graph.facts().may_read::<S>(reserved) || graph.facts().may_write::<S>(reserved) {
                return Err(Error::Link);
            }
        }
        let mut body = self.payload.to_vec();
        for span in &displaced {
            let moved = relocate::<S>(&span.instruction, &at(span.offset)?, &body_at(len)?)?;
            len += moved.bytes.len().get();
            body.push(moved.instruction);
        }
        let out = route.finish(&body_at(len)?)?;
        for ins in out {
            len += Self::size(&ins, &body_at(len)?)?;
            body.push(ins);
        }
        body_at(len)?;
        let displaced_free = self.free.get(..len).ok_or(Error::Capacity)?;
        let body = S::assemble(&self.trampoline, &body).ok_or(Error::Placement)?;
        let mut plan = Plan {
            site: S::assemble(&self.entry, &route.site).ok_or(Error::Placement)?,
            body,
            continuation: route.continuation,
            accesses: Vec::new(),
            displaced,
            original: self.original,
            displaced_free,
            resume,
            stack_peak: peak,
        };
        plan.accesses =
            self.check_windows(&plan, options, &route.reserved, key, reference_bytes)?;
        Ok(plan)
    }

    fn size(i: &S::Instruction, p: &S::AnalysisPoint) -> Result<usize, Error> {
        S::encode_one(i, &p.code_location())
            .map(|b| b.len().get())
            .map_err(|_| Error::Placement)
    }

    fn check_payload(
        &self,
        frame: usize,
        graph: &FlowGraph<S>,
        preserve: &[S::Location],
    ) -> Result<(usize, usize), Error> {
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
                if S::memory(l)
                    || save
                        .as_ref()
                        .is_some_and(|s| S::scratch(l) || (!s.push && s.location == *l))
                    || stack.iter().any(|(r, _)| r == l)
                    || self.outputs.contains(l)
                {
                    continue;
                }
                if preserve
                    .iter()
                    .any(|r| S::storage_relation(r, l) != StorageRelation::Disjoint)
                    || graph.live_in(l, |_| true)[0]
                {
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
}
