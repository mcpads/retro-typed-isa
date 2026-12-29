//! Check a stack allowance for one definition and all its descendants.
//!
//! A [Proof] has already checked the bodies, call slots and return contracts
//! and ruled out cycles between definitions. Its [super::StackUsage::bound]
//! remains unavailable when a call leaves the supplied code. To obtain a
//! conditional limit, supply one additional stack budget per [Boundary].
//! The caller establishes the budgets, including all work below an external
//! call, any reentry and every possible implementation of a callback.
//! A region ends at its declared continuation and a detour at its approved
//! exit. A budget covers a call, never execution after those boundaries.
//! These checks do not establish physical storage, termination or safety
//! under asynchronous interference.

use super::Proof;
use std::collections::{BTreeMap, BTreeSet};

mod certificate;
pub use certificate::LimitCertificate;
mod solve;

/// An open call assumption. One budget at an external entry must cover
/// every invocation. Each guarded callback site has a separate contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Boundary {
    /// Concrete address of an explicitly assumed external function.
    External(u32),
    /// One checked invocation through a guarded word.
    Callback {
        /// Entry of the definition containing the call.
        caller: u32,
        /// Address of the calling instruction before its slot.
        site: u32,
        /// Address of the source word, independent of its contents.
        word: u32,
    },
}

/// Destination reached by one call on a structural chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Entry with a checked body.
    Definition(u32),
    /// The chain ends at a budget supplied by the caller.
    Assumed(Boundary),
}

/// A suspended frame. Only the bytes still live after the slot contribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// Entry of the definition containing this call.
    pub caller: u32,
    /// Address of the calling instruction before its slot.
    pub site: u32,
    /// Suspended bytes, excluding the child's private stack.
    pub depth: u32,
    /// Checked definition or named assumption.
    pub target: Target,
}

/// Failure to justify an exact conditional peak under a byte limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LimitError {
    /// The selected entry has no checked body.
    #[error("missing root definition at {0:#010x}")]
    UnknownRoot(u32),
    /// The same budget key was given twice, even if the amounts agree.
    #[error("duplicate stack budget for {0:?}")]
    Duplicate(Boundary),
    /// This budget is outside the specified root's dependencies.
    #[error("unused stack budget for {0:?}")]
    Unexpected(Boundary),
    /// Every reachable open call requires an explicit budget, even zero.
    #[error("missing stack budget for {0:?}")]
    Missing(Boundary),
    /// The caller and child together need more than u32::MAX bytes.
    #[error("stack cost overflows at {site:#010x} in {caller:#010x}")]
    Overflow {
        /// Definition containing the overflowing call.
        caller: u32,
        /// Address of the calling instruction.
        site: u32,
    },
    /// The computed maximum is above the supplied inclusive limit.
    #[error("stack peak {peak} exceeds limit {limit}")]
    Exceeded {
        /// Additional bytes required at the selected entry.
        peak: u32,
        /// Supplied capacity in bytes.
        limit: u32,
    },
    /// A reachable definition is absent from the certificate.
    #[error("missing stack claim for {0:#010x}")]
    MissingPeak(u32),
    /// A certificate claims a cost for an unrelated or assumed entry.
    #[error("unexpected stack claim for {0:#010x}")]
    UnexpectedPeak(u32),
    /// A local peak or outgoing cost exceeds the claim, or none attains it.
    #[error("stack claim {claimed} at {entry:#010x} requires {required} bytes")]
    WrongPeak {
        /// Address of the definition whose local obligation failed.
        entry: u32,
        /// Proposed byte count.
        claimed: u32,
        /// Maximum from local depth, child proposals and supplied budgets.
        required: u32,
    },
}

type Budgets = BTreeMap<Boundary, u32>;

// Check the complete inventory before using any supplied cost. A smaller
// branch that never determines the maximum still needs all its budgets.
fn inventory(
    required: &BTreeSet<Boundary>,
    supplied: &[(Boundary, u32)],
) -> Result<Budgets, LimitError> {
    let mut budgets = Budgets::new();
    for &(key, amount) in supplied {
        if budgets.insert(key, amount).is_some() {
            return Err(LimitError::Duplicate(key));
        }
    }
    if let Some(&key) = budgets.keys().find(|key| !required.contains(key)) {
        return Err(LimitError::Unexpected(key));
    }
    if let Some(&key) = required.iter().find(|key| !budgets.contains_key(key)) {
        return Err(LimitError::Missing(key));
    }
    Ok(budgets)
}

/// A structural maximum under the listed assumptions and one attaining
/// chain. The chain witnesses costs in the contract. A particular execution
/// need not take its branches or consume its entire external budgets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackReport {
    root: u32,
    certificate: LimitCertificate,
    assumptions: Vec<(Boundary, u32)>,
    chain: Vec<Step>,
    terminal_peak: u32,
}

impl StackReport {
    /// Selected definition.
    pub fn root(&self) -> u32 {
        self.root
    }

    /// Maximum additional bytes below the incoming stack pointer.
    pub fn peak(&self) -> u32 {
        self.certificate.peaks[&self.root]
    }

    /// All reachable budgets in key order, including zero and nonmaximal
    /// dependencies. Empty for a closed proof at this root.
    pub fn assumptions(&self) -> &[(Boundary, u32)] {
        &self.assumptions
    }

    /// Calls from the root to the terminal peak. Ties prefer a local peak,
    /// then the lowest calling instruction address.
    pub fn chain(&self) -> &[Step] {
        &self.chain
    }

    /// Add this local peak or assumed budget to the depths in [Self::chain].
    pub fn terminal_peak(&self) -> u32 {
        self.terminal_peak
    }

    /// Export one cost per reachable definition for [LimitCertificate::check].
    pub fn certificate(&self) -> LimitCertificate {
        self.certificate.clone()
    }

    // The checked graph is acyclic. Each chosen edge attains its parent's
    // cost. No proposed edges or callback identities enter this walk.
    fn finish(
        root: u32,
        limit: u32,
        certificate: LimitCertificate,
        budgets: Budgets,
        next: BTreeMap<u32, Step>,
    ) -> Result<Self, LimitError> {
        let peak = certificate.peaks[&root];
        if peak > limit {
            return Err(LimitError::Exceeded { peak, limit });
        }
        let mut at = root;
        let mut chain = Vec::new();
        let terminal_peak = loop {
            let Some(&step) = next.get(&at) else {
                break certificate.peaks[&at];
            };
            chain.push(step);
            match step.target {
                Target::Definition(target) => at = target,
                Target::Assumed(key) => break budgets[&key],
            }
        };
        Ok(Self {
            root,
            certificate,
            assumptions: budgets.into_iter().collect(),
            chain,
            terminal_peak,
        })
    }
}
