//! Close the post-slot destinations of a checked dispatch over ordinary
//! returning functions. Only the profile-specific prefix checker supplies
//! routes and the byte inventory of its code and immutable table.

pub(crate) use super::architecture::Machine;
use super::{
    Contract, Error, Function, Permit, Proof, aliases::AliasError, architecture::Address,
    storage::StackPlacement, verify_observed,
};
use crate::{
    ByteSpan,
    alignment::Access,
    memory::{Policy, Reason},
};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    ops::RangeInclusive,
};
use typed_isa_core::{AccessKind, LocatedPoint};

#[cfg(kani)]
mod proofs;
#[cfg(all(test, feature = "psx-r3000a"))]
mod tests;

/// One concrete destination or a direct callee. Supply the whole function,
/// including every branch arm and delay slot. No opaque implementations,
/// declared indirect transfers or alternate exits are permitted.
#[derive(Debug)]
pub struct Arm<'a, I, L> {
    /// Unique entry address of this definition.
    pub entry: u32,
    /// Complete instruction inventory of the body.
    pub code: &'a [(u32, I)],
    /// Input requirements and guarantees on every normal return.
    pub contract: Contract<'a, L>,
}

// The slice is borrowed even when an instruction itself is not Copy.
impl<I, L: Copy> Copy for Arm<'_, I, L> {}

impl<I, L: Copy> Clone for Arm<'_, I, L> {
    fn clone(&self) -> Self {
        *self
    }
}

/// One interface shared by the table destinations and the fallback.
///
/// Every destination must declare the required preservation and exact
/// results, without incoming stack arguments or save outputs. Internal
/// callees use ordinary call contracts. The private stack is authorized by
/// placement. Non-stack reads in bodies are unsupported, including reads
/// in callees and slots. Every non-stack write must fit the logical policy
/// and avoid all protected storage through the supplied map.
#[derive(Debug, Clone, Copy)]
pub struct ArmContract<'a, L> {
    /// Required alignment in bytes at entry and every call.
    pub alignment: u32,
    /// Inclusive bound on additional depth below the initial SP.
    pub stack_limit: u32,
    /// Shared concrete SP, allocation, windows and additional protected regions.
    pub placement: StackPlacement<'a>,
    /// Registers to preserve from before the prefix through the return slot.
    pub preserves: &'a [L],
    /// Exact register values required after every return slot. Each root
    /// must declare a constant or an unsigned interval with that sole value.
    pub returns: &'a [(L, u32)],
    /// Logical read and write permissions. Protected regions also apply
    /// through storage aliases and to the entire stack reservation.
    pub memory: Policy<'a>,
}

/// A closed set of checked dispatch destinations and their direct callees.
#[derive(Debug)]
pub struct VerifiedArms {
    proof: Proof,
    roots: Vec<u32>,
    peak: u32,
}

impl VerifiedArms {
    /// The checked definitions and call graph.
    pub fn proof(&self) -> &Proof {
        &self.proof
    }

    /// Distinct dispatch destinations, including the fallback, in address order.
    pub fn roots(&self) -> &[u32] {
        &self.roots
    }

    /// Maximum additional stack depth in bytes across all destinations.
    pub fn peak(&self) -> u32 {
        self.peak
    }
}

/// Failure to close all dispatch routes under the common contract.
#[derive(Debug, thiserror::Error)]
pub enum ArmError<F, L> {
    /// A body or a call failed ordinary function verification.
    #[error(transparent)]
    Calls(#[from] Error<F, L>),
    /// Stack placement, the depth limit or physical write separation failed.
    /// Additional protection indices first cover the placement's regions,
    /// then the memory policy's regions, then the prefix and table regions.
    #[error(transparent)]
    Storage(#[from] AliasError),
    /// There must be at least one route.
    #[error("no dispatch routes")]
    NoRoutes,
    /// A dispatch target lacks a concrete definition.
    #[error("missing dispatch destination {0:#010x}")]
    Missing(u32),
    /// The definition is outside the union of all reachable call trees.
    #[error("unused definition {0:#010x}")]
    Unused(u32),
    /// A dispatch destination cannot use its caller's frame.
    #[error("incoming stack arguments or outputs at dispatch destination {0:#010x}")]
    Stack(u32),
    /// The route does not establish a declared input requirement.
    #[error("unproved input {location:?} on route {route} to {entry:#010x}")]
    Argument {
        /// Index among the prefix checker's post-slot states.
        route: usize,
        /// Destination address.
        entry: u32,
        /// Required input.
        location: L,
    },
    /// A destination does not promise to preserve this register.
    #[error("missing preservation of {location:?} at {entry:#010x}")]
    Preserve {
        /// Destination address.
        entry: u32,
        /// Required preserved register.
        location: L,
    },
    /// A destination does not promise the requested exact result.
    #[error("missing exact result in {location:?} at {entry:#010x}")]
    Return {
        /// Destination address.
        entry: u32,
        /// Required result register.
        location: L,
    },
    /// Duplicate, overlapping or unsupported register declarations.
    #[error("invalid dispatch register {0:?}")]
    Invalid(L),
    /// Non-stack reads are outside this body policy.
    #[error("non-stack read at {site:#010x} in {entry:#010x}")]
    Read {
        /// Containing definition.
        entry: u32,
        /// Reading instruction.
        site: u32,
    },
    /// The logical policy does not authorize the entire possible write.
    #[error("write at {site:#010x} in {entry:#010x}: {reason}")]
    Write {
        /// Containing definition.
        entry: u32,
        /// Writing instruction.
        site: u32,
        /// Underlying policy violation.
        #[source]
        reason: Reason,
    },
}

type Route<L> = (u32, Vec<(L, u32)>);

// Every required value must follow from the state of this particular
// route. Neither an absent fact nor contradictory facts establish it.
fn accepts<L: Eq>(inputs: &[(L, u32)], location: &L, required: &RangeInclusive<u32>) -> bool {
    let mut known = None;
    for (l, n) in inputs {
        if l == location && known.replace(*n).is_some_and(|old| old != *n) {
            return false;
        }
    }
    known.is_some_and(|n| required.contains(&n))
}

pub(crate) fn close<S: Machine>(
    arms: &[Arm<'_, S::Instruction, S::Location>],
    contract: &ArmContract<'_, S::Location>,
    routes: &[Route<S::Location>],
    protected: &[ByteSpan],
) -> Result<VerifiedArms, ArmError<S::SemanticError, S::Location>> {
    if routes.is_empty() {
        return Err(ArmError::NoRoutes);
    }
    let definitions: BTreeMap<_, _> = arms.iter().map(|a| (a.entry, &a.contract)).collect();
    let mut roots = BTreeSet::new();
    for (route, (entry, inputs)) in routes.iter().enumerate() {
        let body = definitions.get(entry).ok_or(ArmError::Missing(*entry))?;
        for (location, required) in body.requires {
            if !accepts(inputs, location, required) {
                return Err(ArmError::Argument {
                    route,
                    entry: *entry,
                    location: *location,
                });
            }
        }
        roots.insert(*entry);
    }

    let proof = bodies::<S>(arms, contract.alignment)?;
    let mut reached = BTreeSet::new();
    for &entry in &roots {
        reached.extend(proof.reachable(entry).ok_or(ArmError::Missing(entry))?);
    }
    if let Some(&extra) = definitions.keys().find(|a| !reached.contains(a)) {
        return Err(ArmError::Unused(extra));
    }

    validate::<S>(contract)?;
    let mut protected_bytes = contract.placement.protected.to_vec();
    protected_bytes.extend_from_slice(contract.memory.protected);
    protected_bytes.extend_from_slice(protected);
    let placement = StackPlacement {
        protected: &protected_bytes,
        ..contract.placement
    };
    let mut peak = 0;
    for &entry in &roots {
        let body = definitions[&entry];
        if body.stack_arguments != 0 || !body.saves.is_empty() {
            return Err(ArmError::Stack(entry));
        }
        for &location in contract.preserves {
            if !body.preserves.contains(&location) {
                return Err(ArmError::Preserve { entry, location });
            }
        }
        for &(location, result) in contract.returns {
            if !body
                .returns
                .iter()
                .any(|(l, value)| *l == location && value.unsigned_range() == Some(result..=result))
            {
                return Err(ArmError::Return { entry, location });
            }
        }
        let checked = proof.verify_store_aliases(entry, contract.stack_limit, placement)?;
        peak = peak.max(checked.stack.report.peak());
        for store in checked.stores {
            contract
                .memory
                .check(Access {
                    kind: AccessKind::Write,
                    bytes: store.bytes,
                })
                .map_err(|reason| ArmError::Write {
                    entry: store.entry,
                    site: store.site,
                    reason,
                })?;
        }
    }
    Ok(VerifiedArms {
        proof,
        roots: roots.into_iter().collect(),
        peak,
    })
}

fn bodies<S: Machine>(
    arms: &[Arm<'_, S::Instruction, S::Location>],
    alignment: u32,
) -> Result<Proof, ArmError<S::SemanticError, S::Location>> {
    let functions: Vec<_> = arms
        .iter()
        .map(|a| Function::new(a.entry, a.code, a.contract))
        .collect();
    // Observe the same state that classifies stack operands in Frame::apply.
    // Visits include callee bodies, delay slots and widened joins. Ordinary
    // stores are provisional until each root passes verify_store_aliases.
    let read = Cell::new(None);
    let proof = verify_observed::<S>(
        &functions,
        alignment,
        &[],
        None,
        |_| Permit::Disjoint,
        |entry, _, step, values| {
            if read.get().is_none()
                && step.semantics.location_accesses.iter().any(|a| {
                    a.kind == AccessKind::Read
                        && matches!(S::memory(&a.location, values), Some(Address::Other))
                })
            {
                read.set(Some((entry, step.point.code_location())));
            }
        },
    )?;
    if let Some((entry, site)) = read.get() {
        return Err(ArmError::Read { entry, site });
    }
    Ok(proof.graph)
}

fn validate<S: Machine>(
    contract: &ArmContract<'_, S::Location>,
) -> Result<(), ArmError<S::SemanticError, S::Location>> {
    let registers = S::registers();
    let variable =
        |r: &S::Location| registers.contains(r) && *r != S::SP && S::initial(r).is_none();
    for (i, r) in contract.preserves.iter().enumerate() {
        if !variable(r) || contract.preserves[..i].contains(r) {
            return Err(ArmError::Invalid(*r));
        }
    }
    for (i, (r, _)) in contract.returns.iter().enumerate() {
        if !variable(r)
            || *r == S::LINK
            || !S::entry_base(r)
            || contract.preserves.contains(r)
            || contract.returns[..i].iter().any(|(prev, _)| prev == r)
        {
            return Err(ArmError::Invalid(*r));
        }
    }
    Ok(())
}
