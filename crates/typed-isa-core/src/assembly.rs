//! Shared facts and failures for local direct-control checks.

use crate::{InstructionSpan, ResolvedLabel};

#[cfg(kani)]
mod proofs;

/// Architectural kind of a direct control transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectControlKind {
    /// A branch or jump without an architectural return site.
    Transfer,
    /// A transfer that establishes an architectural return site.
    LinkedTransfer,
}

/// Source placement and destination of one direct control edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalControlSite<C> {
    /// Source instruction's byte offset in the assembled output.
    pub offset: usize,
    /// Source architectural location.
    pub source: C,
    /// Destination architectural location.
    pub target: C,
    /// Transfer or linked transfer, as classified by static semantics.
    pub kind: DirectControlKind,
}

/// Why a local direct edge cannot satisfy the assembled entry contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalControlFailure<S> {
    /// The destination names data, an instruction interior, or a defined end.
    NotInstruction,
    /// The derived arrival state contradicts the declared destination state.
    StateMismatch {
        /// State on arrival, after any applicable delay slot.
        arrival: S,
        /// State used to lower the destination instruction.
        required: S,
    },
    /// An explicit entry declaration does not admit this arrival state.
    UnadmittedState {
        /// Derived state on arrival.
        arrival: S,
        /// States explicitly admitted at the destination.
        admitted: Vec<S>,
    },
    /// Required arrival state cannot be derived from the instruction and slot.
    UnavailableState,
}

/// Validated modes for a straight-line entry prologue.
///
/// Only profiles with known straight-line mode convergence expose these records.
/// Every admitted mode must preserve instruction identity and static effects
/// through the prologue and reach `settled` in `settled_mode`. This is not a
/// whole-program fallthrough, runtime-value equivalence, or callee-return proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryModes<C, S> {
    /// Instruction start at which the declared modes are admitted.
    pub entry: C,
    /// First instruction after the prologue, not executed by this check.
    pub settled: C,
    /// Admitted states, deduplicated in declaration order.
    pub modes: Vec<S>,
    /// Declared mode of the instruction at `settled`.
    pub settled_mode: S,
}

/// Why an entry-mode declaration cannot be established.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryModeFailure<S> {
    /// A declaration admits no states.
    EmptyModes,
    /// Another declaration already owns this entry address, possibly by an alias.
    DuplicateEntry,
    /// An endpoint or a position inside the prologue is not an instruction start.
    NotInstruction,
    /// The settlement point precedes the entry.
    InvalidRange,
    /// The bytes have a different typed identity or extent under an admitted mode.
    EncodingMismatch,
    /// Static accesses or references differ from those under the lowering mode.
    EffectsMismatch,
    /// The prologue contains a transfer, return, or other control boundary.
    UnsupportedControl,
    /// Required semantics or successor mode cannot be established.
    UnavailableState,
    /// The prologue does not reach its declared settled mode.
    StateMismatch {
        /// Actual mode derived at the settlement point.
        arrival: S,
        /// Declared mode at that point.
        required: S,
    },
}

/// A structured failure of an explicit entry-mode declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryModeError<C, S> {
    /// Declared entry address.
    pub entry: C,
    /// Address at which validation failed.
    pub at: C,
    /// Admitted initial mode being checked, absent for declaration/layout errors.
    pub mode: Option<S>,
    /// Layout, instruction, or state failure.
    pub failure: EntryModeFailure<S>,
}

impl<C: std::fmt::Debug, S: std::fmt::Debug> std::fmt::Display for EntryModeError<C, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "entry {:?} under {:?} at {:?}: {:?}",
            self.entry, self.mode, self.at, self.failure
        )
    }
}

impl<C: std::fmt::Debug, S: std::fmt::Debug> std::error::Error for EntryModeError<C, S> {}

/// Structured diagnostic for an invalid local direct control transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalControlError<C, S = ()> {
    /// Source and destination of the rejected edge.
    pub site: LocalControlSite<C>,
    /// All user-defined names at the destination, in inventory order.
    pub labels: Vec<String>,
    /// Boundary or state contradiction.
    pub failure: LocalControlFailure<S>,
}

impl<C: Copy + Eq> LocalControlSite<C> {
    /// Attach a failure and the destination's label names to this edge.
    pub fn error<S>(
        self,
        labels: &[ResolvedLabel<C>],
        failure: LocalControlFailure<S>,
    ) -> LocalControlError<C, S> {
        LocalControlError {
            site: self,
            labels: labels
                .iter()
                .filter(|label| label.location == self.target)
                .map(|label| label.name.clone())
                .collect(),
            failure,
        }
    }
}

impl<C: std::fmt::Debug, S: std::fmt::Debug> std::fmt::Display for LocalControlError<C, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "local {:?} at output offset {:#x} ({:?}) to {:?} {:?}: {:?}",
            self.site.kind,
            self.site.offset,
            self.site.source,
            self.site.target,
            self.labels,
            self.failure
        )
    }
}

impl<C: std::fmt::Debug, S: std::fmt::Debug> std::error::Error for LocalControlError<C, S> {}

/// Locate a direct destination in a checked output's instruction inventory.
///
/// `target_offset` is supplied by the profile's architectural address model;
/// `None` means that the destination cannot be mapped into this output's address
/// space. No universal CPU-address arithmetic is performed here. Spans must be
/// sorted by output offset. A defined end remains local and is refused, while an
/// undefined destination outside the output returns `Ok(None)`.
///
/// This checks only instruction boundaries. The caller must separately validate
/// any required entry state and compose delay slots before claiming compatibility.
pub fn validate_local_control_target<C: Copy + Eq, I, S>(
    spans: &[InstructionSpan<C, I>],
    labels: &[ResolvedLabel<C>],
    output_len: usize,
    target_offset: Option<usize>,
    site: LocalControlSite<C>,
) -> Result<Option<usize>, LocalControlError<C, S>> {
    if let Some(offset) = target_offset.filter(|&offset| offset < output_len) {
        if let Ok(index) = spans.binary_search_by_key(&offset, |span| span.offset)
            && spans[index].location == site.target
        {
            return Ok(Some(index));
        }
        return Err(site.error(labels, LocalControlFailure::NotInstruction));
    }
    if labels.iter().any(|label| label.location == site.target) {
        return Err(site.error(labels, LocalControlFailure::NotInstruction));
    }
    Ok(None)
}
