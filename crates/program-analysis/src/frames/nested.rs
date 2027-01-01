//! Compose checked routine inventories. A routine's local maximum may
//! occur far from a call. Every edge therefore retains its own depth.
use super::{ByteSpan, Error, Interface, Machine, Proof, bounds, inspect};
use super::{StackConvention, StackError, StackReservation};
use crate::memory::{OutputError, StorageWindow};
use code::Code;
mod code;
use std::collections::{HashMap, VecDeque};
mod certificate;
pub use certificate::{CallCertificate, CallCertificateError, StackClaim};
use typed_isa_core::{LocatedPoint, StaticSemantics};

/// Locally checked body and its still-open call assumptions. Construct it
/// using a profile's `certify` function. ARM and Thumb can share a call
/// graph within a CPU revision. The original [Proof] cannot stand in for
/// the checked code and its exact call sites.
#[derive(Debug)]
pub struct Routine<S: StaticSemantics, R, K = ()> {
    entry: S::AnalysisPoint,
    preserves: Vec<R>,
    returns: K,
    alignment: u32,
    limit: u32,
    stack: StackConvention,
    code: Code,
    local: Proof,
    sites: Vec<Site<S::AnalysisPoint, R, K>>,
}

#[derive(Debug)]
struct Site<P, R, K> {
    target: P,
    preserves: Vec<R>,
    returns: K,
    record: u32,
}

impl<S: StaticSemantics, R, K> Routine<S, R, K> {
    /// Check this routine's fixed bytes, in original instruction order.
    /// Map each byte separately using the same bus coordinates as
    /// [StackBounds::verify_storage]. Call targets remain assumptions.
    pub fn check_output(
        &self,
        output: &[u8],
        offset: impl Fn(u32) -> Option<usize>,
    ) -> Result<(), OutputError> {
        self.code.check_output(output, offset)
    }

    /// Single-body proof under the declared call assumptions.
    pub fn local(&self) -> &Proof {
        &self.local
    }
}

type Certificate<S, Family> = Routine<Family, <S as Machine>::Reg, <S as Machine>::Kind>;

pub(super) fn certify<S, Family>(
    code: &[(S::CodeLocation, S::Instruction)],
    entry: S::AnalysisPoint,
    contract: &Interface<'_, S>,
) -> Result<Certificate<S, Family>, Error<S::SemanticError>>
where
    S: Machine,
    Family: StaticSemantics<AnalysisPoint = S::AnalysisPoint>,
{
    let bytes = vec![std::cell::OnceCell::new(); code.len()];
    let checked = inspect::<S>(code, entry, contract, Some(&bytes), S::effect)?;
    let mut sites: Vec<_> = contract.calls.iter().zip(checked.records).collect();
    // The local proof reports calls by original instruction index,
    // independently of the order in which contracts were declared.
    sites.sort_unstable_by_key(|(c, _)| c.input);
    Ok(Routine {
        entry,
        preserves: contract.preserves.to_vec(),
        returns: contract.returns,
        alignment: contract.alignment,
        limit: checked.limit,
        stack: S::stack(entry, contract.returns),
        code: Code::local(checked.spans, bytes),
        local: checked.proof,
        sites: sites
            .into_iter()
            .map(|(c, record)| Site {
                target: c.target,
                preserves: c.preserves.to_vec(),
                returns: c.returns,
                record,
            })
            .collect(),
    })
}

/// One suspended caller on a path attaining a structural peak.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallStep {
    /// Caller index in the supplied routine list.
    pub caller: usize,
    /// Call instruction index in the caller's original inventory.
    pub input: usize,
    /// Live bytes immediately before this call, relative to caller entry.
    pub depth: u32,
    /// Additional bytes pushed by the transfer itself.
    pub record: u32,
    /// Callee index in the supplied routine list.
    pub callee: usize,
}

/// Reason a collection of locally checked routines could not be linked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CallError {
    /// The collection contains no routine.
    #[error("empty routine list")]
    Empty,
    /// Overlapping bodies. Indices refer to the concatenated instruction
    /// inventories, including bus projection for MC68000.
    #[error(transparent)]
    Layout(#[from] bounds::Error),
    /// No matching instruction entry including context.
    #[error("missing target at routine {caller}, input {input}")]
    Missing {
        /// Routine index.
        caller: usize,
        /// Original instruction index.
        input: usize,
    },
    /// The callee does not return as declared or omits a preservation guarantee.
    #[error("incompatible callee at {0:?}")]
    Contract(CallStep),
    /// The callee's entry alignment cannot be guaranteed after the transfer.
    #[error("unaligned callee at {0:?}")]
    Alignment(CallStep),
    /// Depth exceeds the caller's stack limit or the result type.
    #[error("nested stack exceeds capacity at {0:?}")]
    Capacity(CallStep),
    /// An unresolved dependency cycle prevents a finite proof.
    #[error("recursive calls")]
    Recursion,
}

#[derive(Debug, Clone, Copy)]
struct Cost {
    rank: usize,
    peak: u32,
    next: Option<CallStep>,
    stack: StackConvention,
    alignment: u32,
}

/// Maximum additional stack bytes for each supplied entry, excluding its
/// incoming return record. Indices are stable under graph traversal.
#[derive(Debug)]
pub struct StackBounds {
    costs: Vec<Cost>,
    code: Code,
}

impl StackBounds {
    /// Check all certified routines against one snapshot, including
    /// leaves outside the maximum-depth chain. Require distinct positions
    /// across routines. Use bus addresses, including the bank on W65C816
    /// and the 24-bit bus projection on MC68000.
    ///
    /// Both [verify_calls] and [CallCertificate::check] bind the original
    /// certified routines. A proposal cannot supply instruction bytes.
    pub fn check_output(
        &self,
        output: &[u8],
        offset: impl Fn(u32) -> Option<usize>,
    ) -> Result<(), OutputError> {
        self.code.check_output(output, offset)
    }

    /// Upper bound for all ordinary structural paths from this routine.
    pub fn peak(&self, routine: usize) -> Option<u32> {
        Some(self.costs.get(routine)?.peak)
    }

    /// Place this entry's [peak](Self::peak) and incoming record in
    /// `area`. Supply the architectural SP after entry, before the first
    /// instruction, and bus coordinates for the spans and windows.
    /// MC68000 projects A7 to 24 bits. W65C816 S points at a free byte.
    ///
    /// Require distinct storage for every reserved byte, disjoint from
    /// the entire certified code inventory and all protected spans.
    /// Map every such byte. An unused part of the allocation needs no
    /// mapping. The caller establishes permissions, the incoming return
    /// contents, a stable mapping and isolation from external effects.
    pub fn verify_storage(
        &self,
        routine: usize,
        sp: u32,
        area: ByteSpan,
        protected: &[ByteSpan],
        windows: &[StorageWindow],
    ) -> Result<StackReservation, StackError> {
        let body = self
            .costs
            .get(routine)
            .ok_or(StackError::UnknownRoutine(routine))?;
        let reservation = body
            .stack
            .reserve(sp, body.peak, body.alignment, area, protected)?;
        reservation.check_storage(windows, &self.code.spans, protected)?;
        Ok(reservation)
    }

    /// One chain attaining the structural bound, outermost first.
    /// The last body contributes its local peak. An empty chain means
    /// the starting routine itself attains the maximum.
    pub fn chain(&self, routine: usize) -> Option<Vec<CallStep>> {
        let mut cost = self.costs.get(routine)?;
        let mut path = Vec::new();
        while let Some(step) = cost.next {
            path.push(step);
            cost = &self.costs[step.callee];
        }
        Some(path)
    }
}

fn charge(
    site: CallStep,
    caller: u32,
    callee: u32,
    child: u32,
    limit: u32,
) -> Result<u32, CallError> {
    let depth = site
        .depth
        .checked_add(site.record)
        .ok_or(CallError::Capacity(site))?;
    if !caller.is_multiple_of(callee) || !depth.is_multiple_of(callee) {
        return Err(CallError::Alignment(site));
    }
    depth
        .checked_add(child)
        .filter(|&n| n <= limit)
        .ok_or(CallError::Capacity(site))
}

/// Close **all** direct-call assumptions and compute the maximum
/// additional stack space for every entry. Require disjoint definitions
/// and an acyclic call graph. Repeated sites to one callee remain distinct.
/// The caller supplies adequate aligned storage with no unmodeled aliases,
/// asynchronous interference or wrap. No stack addresses are inferred.
pub fn verify_calls<S, R, K>(routines: &[Routine<S, R, K>]) -> Result<StackBounds, CallError>
where
    S: StaticSemantics,
    S::AnalysisPoint: LocatedPoint,
    R: Eq,
    K: Eq,
{
    if routines.is_empty() {
        return Err(CallError::Empty);
    }
    let code = Code::linked(routines.iter().map(|r| &r.code));
    bounds::check_disjoint(&code.spans)?;
    let entries: HashMap<_, _> = routines
        .iter()
        .enumerate()
        .map(|(i, r)| (r.entry.code_location(), i))
        .collect();
    let mut callers = vec![Vec::new(); routines.len()];
    let mut pending = Vec::with_capacity(routines.len());
    let mut ready = VecDeque::new();
    let mut costs = Vec::with_capacity(routines.len());
    for (caller, body) in routines.iter().enumerate() {
        for (&(input, depth), site) in body.local.calls.iter().zip(&body.sites) {
            let callee = entries
                .get(&site.target.code_location())
                .copied()
                .filter(|&i| routines[i].entry == site.target)
                .ok_or(CallError::Missing { caller, input })?;
            let step = CallStep {
                caller,
                input,
                depth,
                record: site.record,
                callee,
            };
            let other = &routines[callee];
            if site.returns != other.returns
                || !site.preserves.iter().all(|r| other.preserves.contains(r))
            {
                return Err(CallError::Contract(step));
            }
            callers[callee].push(step);
        }
        pending.push(body.sites.len());
        if body.sites.is_empty() {
            ready.push_back(caller);
        }
        costs.push(Cost {
            rank: 0,
            peak: body.local.peak,
            next: None,
            stack: body.stack,
            alignment: body.alignment,
        });
    }
    // Only a fully discharged callee can contribute to a caller. This
    // uses no host recursion even for a chain with many small frames.
    while let Some(i) = ready.pop_front() {
        for &step in &callers[i] {
            let j = step.caller;
            let body = &routines[j];
            let depth = charge(
                step,
                body.alignment,
                routines[i].alignment,
                costs[i].peak,
                body.limit,
            )?;
            if depth > costs[j].peak {
                costs[j].peak = depth;
                costs[j].next = Some(step);
            }
            // Each discharged body adds one to a chain of distinct routines.
            // Keep this evidence even for calls that do not raise the peak.
            costs[j].rank = costs[j].rank.max(costs[i].rank + 1);
            pending[j] -= 1;
            if pending[j] == 0 {
                ready.push_back(j);
            }
        }
    }
    if pending.iter().any(|&n| n != 0) {
        return Err(CallError::Recursion);
    }
    Ok(StackBounds { costs, code })
}

#[cfg(kani)]
mod proofs;
