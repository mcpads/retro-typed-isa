//! Optional proofs of private stack storage and [nested call bounds](verify_calls).
//!
//! All instructions and direct callees must be declared. Check an entire
//! control-flow graph, including both arms of branches. Each normal return
//! must recover the original continuation, balance the frame and satisfy
//! the requested register guarantees. Use [verify_calls] to discharge
//! direct calls and [StackBounds::verify_storage] to place the stack.
//! The caller supplies entry facts, the storage map and isolation from
//! external effects. No device or ABI is inferred.
use crate::{ByteSpan, bounds, memory::ImageAddress};
use std::{
    cell::{Cell, OnceCell, RefCell},
    hash::Hash,
};
use typed_isa_core::{
    ControlAction, ControlTarget, FlowGraph, InstructionBytes, LocatedPoint, PathAction, PathError,
    PathProfile, PathStep, StaticSemantics,
};
mod nested;
mod state;
mod storage;
pub use nested::{
    CallCertificate, CallCertificateError, CallError, CallStep, Routine, StackBounds, StackClaim,
    verify_calls,
};
use state::State;
use storage::StackConvention;
pub use storage::{StackError, StackReservation, StackTarget};
#[cfg(feature = "arm7tdmi")]
pub mod arm;
#[cfg(feature = "m68000-core")]
pub mod m68000;
#[cfg(feature = "w65c816")]
pub mod w65c816;
#[cfg(feature = "z80-core")]
pub mod z80;

/// One external callee assumed to return to the architectural continuation,
/// with the caller's SP, frame bytes and required processor context intact.
/// An unlisted register is volatile. Return address storage created by the
/// call itself belongs to the callee.
#[derive(Debug, Clone, Copy)]
pub struct Call<'a, P, R, K = ()> {
    /// Original instruction index of the call.
    pub input: usize,
    /// Exact destination including the callee's execution state.
    pub target: P,
    /// Register identities guaranteed to survive this call.
    pub preserves: &'a [R],
    /// Required callee return convention.
    pub returns: K,
}

/// Interface for one exact entry. Callee assumptions are per instruction.
#[derive(Debug, Clone, Copy)]
pub struct Contract<'a, P, R, K = ()> {
    /// Required SP alignment at entry and immediately before each call.
    pub alignment: u32,
    /// Entry values required at all normal returns.
    pub preserves: &'a [R],
    /// Return convention required by this routine's own caller.
    pub returns: K,
    /// Exactly one external assumption for each call.
    pub calls: &'a [Call<'a, P, R, K>],
}

/// Checked local costs. Excludes the incoming return record, callees'
// private frames and asynchronous activity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proof {
    /// Maximum additional stack bytes, including outgoing return records.
    pub peak: u32,
    /// Pairs of call input and local depth before the outgoing record,
    /// sorted by original input index.
    pub calls: Vec<(usize, u32)>,
    /// Normal return input indices in the original inventory.
    pub exits: Vec<usize>,
}

/// A path that cannot satisfy the declared convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Violation {
    /// Unsupported transfer, processor state or memory effect.
    #[error("unsupported frame effect")]
    Unsupported,
    /// A transfer escapes the private frame or SP cannot be balanced.
    #[error("invalid stack extent or adjustment")]
    Stack,
    /// Wrong link value, return record, instruction set or mode.
    #[error("return address or state mismatch")]
    Return,
    /// Callee, call alignment or return convention disagrees with the listing.
    #[error("unproved call interface")]
    Call,
    /// Index in [Contract::preserves] that lost its entry value.
    #[error("unproved preserved register {0}")]
    Preserve(usize),
    /// The concrete encoded span is not representable.
    #[error("invalid instruction placement")]
    Placement,
}

/// Invalid declarations, placement or path proof.
#[derive(Debug, thiserror::Error)]
pub enum Error<E: std::error::Error + 'static> {
    /// Invalid entry, alignment or preserved-register list.
    #[error("invalid frame contract")]
    Contract,
    /// Duplicate, invalid, local or unused call declaration by list index.
    #[error("invalid call declaration {0}")]
    Declaration(usize),
    /// Overlapping instruction spans.
    #[error(transparent)]
    Layout(#[from] bounds::Error),
    /// Failure on the exact routine inventory.
    #[error(transparent)]
    Path(#[from] PathError<E, Violation>),
}

enum Effect<K> {
    Ordinary,
    Call { record: u32, returns: K },
    Return,
}

trait Machine:
    StaticSemantics<
        CodeLocation: Hash + ImageAddress,
        AnalysisPoint: LocatedPoint<CodeLocation = Self::CodeLocation> + Copy,
    >
{
    type Reg: Copy + Eq;
    type Kind: Copy + Eq;
    const ALIGN: u32;
    fn stack(entry: Self::AnalysisPoint, returns: Self::Kind) -> StackConvention;
    fn limit(_: Self::AnalysisPoint, _: Self::Kind) -> u32 {
        u32::MAX
    }
    fn profile(_: &Self::AnalysisPoint) -> Result<PathProfile<Self>, Self::SemanticError> {
        Ok(PathProfile::of::<Self>())
    }
    fn domain(entry: Self::AnalysisPoint) -> Option<Vec<Self::Reg>>;
    fn effect(
        entry: Self::AnalysisPoint,
        returns: Self::Kind,
        step: &PathStep<'_, Self>,
        state: &mut State<Self::Reg>,
    ) -> Result<Effect<Self::Kind>, Violation>;
    fn address(at: &Self::CodeLocation, width: u32) -> Option<ByteSpan> {
        at.instruction_bytes(width)
    }
    fn span(
        step: &PathStep<'_, Self>,
        retain: Option<&OnceCell<Option<InstructionBytes>>>,
    ) -> Option<ByteSpan> {
        let at = step.point.code_location();
        let profile = Self::profile(step.point).ok()?;
        // A node has one propagated point, even on repeated worklist visits.
        // Local verification needs only the length. A certificate also
        // keeps the exact bytes in the mode established at this instruction.
        let exact = retain.and_then(|slot| {
            slot.get_or_init(|| profile.exact_bytes(step.instruction, &at))
                .as_ref()
        });
        let len = exact
            .map(InstructionBytes::len)
            .or_else(|| profile.encoded_len(step.instruction, &at))?;
        Self::address(&at, u32::try_from(len.get()).ok()?)
    }
}

type Interface<'a, S> =
    Contract<'a, <S as StaticSemantics>::AnalysisPoint, <S as Machine>::Reg, <S as Machine>::Kind>;

fn verify<S: Machine>(
    code: &[(S::CodeLocation, S::Instruction)],
    entry: S::AnalysisPoint,
    contract: &Interface<'_, S>,
) -> Result<Proof, Error<S::SemanticError>> {
    Ok(inspect::<S>(code, entry, contract, None, S::effect)?.proof)
}

// Keep the bytes and architectural records from the actual checked
// instructions. Neither can be recovered from a caller-supplied Proof.
struct Checked {
    proof: Proof,
    spans: Vec<ByteSpan>,
    records: Vec<u32>,
    limit: u32,
}

fn inspect<S: Machine>(
    code: &[(S::CodeLocation, S::Instruction)],
    entry: S::AnalysisPoint,
    contract: &Interface<'_, S>,
    retain: Option<&[OnceCell<Option<InstructionBytes>>]>,
    effect: impl Fn(
        S::AnalysisPoint,
        S::Kind,
        &PathStep<'_, S>,
        &mut State<S::Reg>,
    ) -> Result<Effect<S::Kind>, Violation>,
) -> Result<Checked, Error<S::SemanticError>> {
    let registers = S::domain(entry).ok_or(Error::Contract)?;
    let valid = |regs: &[S::Reg]| {
        regs.iter()
            .enumerate()
            .all(|(i, r)| registers.contains(r) && !regs[..i].contains(r))
    };
    if !contract.alignment.is_power_of_two()
        || contract.alignment < S::ALIGN
        || !valid(contract.preserves)
    {
        return Err(Error::Contract);
    }
    let mut names = vec![None; code.len()];
    for (j, c) in contract.calls.iter().enumerate() {
        if c.input >= code.len() || names[c.input].replace(j).is_some() || !valid(c.preserves) {
            return Err(Error::Declaration(j));
        }
    }
    let limit = S::limit(entry, contract.returns);
    let peak = Cell::new(0);
    let calls = RefCell::new(vec![None; code.len()]);
    let exits = RefCell::new(vec![false; code.len()]);
    let bytes = RefCell::new(vec![None; code.len()]);
    let check = |step: PathStep<'_, S>, s: &mut State<S::Reg>| {
        let i = step.index;
        bytes.borrow_mut()[i] =
            Some(S::span(&step, retain.map(|cells| &cells[i])).ok_or(Violation::Placement)?);
        let flow = &step.semantics.control_flow;
        let action = match (effect(entry, contract.returns, &step, s)?, &flow.action) {
            (
                Effect::Ordinary,
                ControlAction::Continue
                | ControlAction::Transfer {
                    target: ControlTarget::Direct(_),
                },
            ) => PathAction::Continue,
            (
                Effect::Call { record, returns },
                ControlAction::LinkedTransfer {
                    target: ControlTarget::Direct(t),
                    ..
                },
            ) => {
                let c = &contract.calls[names[i].ok_or(Violation::Call)?];
                if c.target != *t
                    || c.returns != returns
                    || !s.depth.is_multiple_of(contract.alignment)
                {
                    return Err(Violation::Call);
                }
                calls.borrow_mut()[i] = Some((s.depth, record));
                peak.set(
                    peak.get().max(
                        s.depth
                            .checked_add(record)
                            .filter(|&n| n <= limit)
                            .ok_or(Violation::Stack)?,
                    ),
                );
                s.forget(|r| !c.preserves.contains(&r));
                PathAction::ResumeCall
            }
            (
                Effect::Return,
                ControlAction::Return { .. }
                | ControlAction::Transfer {
                    target: ControlTarget::Indirect(_),
                },
            ) => {
                if s.depth != 0 {
                    return Err(Violation::Stack);
                }
                if let Some(k) = contract
                    .preserves
                    .iter()
                    .position(|&r| s.get(r) != Some(state::Value::Entry(r)))
                {
                    return Err(Violation::Preserve(k));
                }
                exits.borrow_mut()[i] = true;
                PathAction::Exit
            }
            _ => return Err(Violation::Unsupported),
        };
        if !s.depth.is_multiple_of(S::ALIGN) || s.depth > limit {
            return Err(Violation::Stack);
        }
        peak.set(peak.get().max(s.depth));
        Ok(action)
    };
    FlowGraph::<S>::verify_paths_with_profiles(
        code,
        entry,
        S::profile,
        |_, _| false,
        State::new(&registers),
        State::join,
        check,
    )?;
    let spans = bytes
        .into_inner()
        .into_iter()
        .map(|x| x.expect("visited input"))
        .collect::<Vec<_>>();
    let order = bounds::disjoint_order(&spans)?;
    let depths = calls.into_inner();
    for (j, c) in contract.calls.iter().enumerate() {
        let Some(first) = S::address(&c.target.code_location(), 1) else {
            return Err(Error::Declaration(j));
        };
        let pos = order.partition_point(|&i| spans[i].last() < first.first());
        if depths[c.input].is_none() || order.get(pos).is_some_and(|&i| spans[i].overlaps(first)) {
            return Err(Error::Declaration(j));
        }
    }
    let records = contract
        .calls
        .iter()
        .map(|c| depths[c.input].unwrap().1)
        .collect();
    let proof = Proof {
        peak: peak.get(),
        calls: depths
            .into_iter()
            .enumerate()
            .filter_map(|(i, d)| Some((i, d?.0)))
            .collect(),
        exits: exits
            .into_inner()
            .into_iter()
            .enumerate()
            .filter_map(|(i, r)| r.then_some(i))
            .collect(),
    };
    Ok(Checked {
        proof,
        spans,
        records,
        limit,
    })
}
