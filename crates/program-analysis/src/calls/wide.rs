//! Function sets for VR4300 and R5900 with explicit 64-bit GPR contracts.
//!
//! Each definition has one entry. The caller supplies a valid incoming r31,
//! a stable non-aliased stack disjoint from the code, and a power-of-two
//! entry SP alignment (at least four). SP and all frame positions fit a
//! single nonwrapping sign-extended 32-bit address interval. Assume normal
//! completion without interference and the declared external interfaces.
//! These are convention checks, independent of the CPU's choice of ABI.
//!
//! The policy admits integer code, local direct branches, SP-relative data,
//! JAL, declared JALR to r31 and JR r31. It samples targets before the slot
//! and checks arguments and results after it. A child's writable argument
//! bytes invalidate caller saves even for a known body. External calls keep
//! the transitive [StackUsage::bound] open. No unlisted GPR preservation,
//! stack mapping, absence of traps or termination is inferred.

mod architecture;
mod frame;
#[cfg(kani)]
mod proofs;
mod stack;
mod values;

pub use super::dependencies::{Call, Dependencies as Proof, StackUsage};
use super::dependencies::{Failure, Local};
use crate::{ReadyPathError, paths};
use architecture::{Machine, Register};
use frame::Frame;
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    ops::RangeInclusive,
};
use typed_isa_core::{IndirectCall, PathPolicy, PathRoutes};

impl<A: Copy + Into<u64> + TryFrom<u64>> Proof<A> {
    /// Compare every definition and delay slot, in the original input order,
    /// with a fixed snapshot. Map each CPU byte independently, keeping all
    /// address bits. File positions must be distinct across definitions.
    /// Assumed external bodies and runtime stack contents remain unchecked.
    pub fn check_output(
        &self,
        output: &[u8],
        offset: impl Fn(A) -> Option<usize>,
    ) -> Result<(), crate::memory::OutputError<A>> {
        self.installed
            .check(&mut crate::memory::image::output::Checker::new(
                output, offset,
            ))
    }
}

/// Guarantee about bits 63..0 at every normal return.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output<R> {
    /// The exact value of another GPR at entry.
    Entry(R),
    /// An inclusive unsigned interval, including singleton constants.
    Range(RangeInclusive<u64>),
}

/// Requirements and guarantees for one conventional returning function.
/// Register lists contain no duplicates. SP balance is implicit. Requires
/// and returns exclude zero, SP and r31. Word inputs may include r31.
/// Output destinations cannot also appear in the low-half preservation list.
#[derive(Debug, Clone, Copy)]
pub struct Contract<'a, R> {
    /// Writable byte count starting at entry SP, with no rounding.
    pub stack_arguments: u32,
    /// Inclusive bounds on bits 63..0 of entry GPRs.
    pub requires: &'a [(R, RangeInclusive<u64>)],
    /// Entry GPRs whose low 64 bits already equal a sign-extended word.
    /// A separate range requirement on the same input is not allowed.
    pub word_inputs: &'a [R],
    /// Preserve bits 63..0, including all of a VR4300 GPR.
    pub preserves: &'a [R],
    /// Preserve R5900 bits 127..64. List both halves to require all 128 bits.
    /// This list must be empty on VR4300.
    pub preserves_upper: &'a [R],
    /// Simultaneous scalar results, substituting inputs at the end of the call slot.
    pub returns: &'a [(R, Output<R>)],
}

impl<R> Default for Contract<'_, R> {
    fn default() -> Self {
        Self {
            stack_arguments: 0,
            requires: &[],
            word_inputs: &[],
            preserves: &[],
            preserves_upper: &[],
            returns: &[],
        }
    }
}

impl<R> Contract<'_, R> {
    fn valid(&self) -> bool
    where
        R: Register,
    {
        let ordinary = |r: R| r != R::ZERO && r != R::SP && r != R::RA;
        let mut inputs = BTreeSet::new();
        let mut outputs = BTreeSet::new();
        let mut upper = BTreeSet::new();
        self.requires
            .iter()
            .all(|(r, b)| ordinary(*r) && !b.is_empty() && inputs.insert(*r))
            && self
                .word_inputs
                .iter()
                .all(|&r| (ordinary(r) || r == R::RA) && inputs.insert(r))
            && self
                .preserves
                .iter()
                .all(|&r| (ordinary(r) || r == R::RA) && outputs.insert(r))
            && self
                .preserves_upper
                .iter()
                .all(|&r| R::EE && r != R::ZERO && upper.insert(r))
            && self.returns.iter().all(|(r, value)| {
                ordinary(*r)
                    && outputs.insert(*r)
                    && match value {
                        Output::Entry(source) => ordinary(*source),
                        Output::Range(b) => !b.is_empty(),
                    }
            })
    }
}

/// One definition or an explicitly trusted external interface.
#[derive(Debug, Clone)]
pub struct Function<'a, A, I, R> {
    entry: A,
    code: Option<&'a [(A, I)]>,
    contract: Contract<'a, R>,
    indirect: &'a [(A, A)],
}

impl<'a, A, I, R> Function<'a, A, I, R> {
    /// Check all supplied instructions from this unique entry.
    pub fn new(entry: A, code: &'a [(A, I)], contract: Contract<'a, R>) -> Self {
        Self {
            entry,
            code: Some(code),
            contract,
            indirect: &[],
        }
    }
    /// Assume this interface, including balanced SP and a normal return.
    pub fn external(entry: A, contract: Contract<'a, R>) -> Self {
        Self {
            entry,
            code: None,
            contract,
            indirect: &[],
        }
    }
    /// Exact (JALR owner, target entry) pairs. The target register must
    /// independently establish the declared address on every incoming path.
    pub fn with_indirect_calls(mut self, sites: &'a [(A, A)]) -> Self {
        self.indirect = sites;
        self
    }
}

/// Reason a reachable path could not establish its interface.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Violation<A, R> {
    /// A call reached an entry without a declaration.
    #[error("undeclared target {0:#x}")]
    Target(A),
    /// A JALR address could not be proved.
    #[error("unproved indirect target at {0:#x}")]
    Indirect(A),
    /// The incoming return address or the callee's link was lost.
    #[error("invalid link")]
    Link,
    /// Misaligned, inaccessible, overflowing or unbalanced stack.
    #[error("invalid stack access, adjustment or boundary")]
    Stack,
    /// A precondition, preservation or result obligation failed.
    #[error("unproved scalar register {0:?}")]
    Register(R),
    /// An R5900 upper-half preservation obligation failed.
    #[error("unproved upper half of {0:?}")]
    Upper(R),
    /// The instruction lies outside this convention.
    #[error("unsupported instruction or transfer")]
    Unsupported,
}

/// Function-set diagnostics. Path failures refer to original input indices.
#[derive(Debug, thiserror::Error)]
pub enum Error<A, F, L, R> {
    /// Bad alignment or no checked body.
    #[error("invalid configuration")]
    Configuration,
    /// Unaligned address, duplicate ownership or missing JALR owner.
    #[error("invalid instruction inventory at {0:#x}")]
    Inventory(A),
    /// Invalid or conflicting interface declarations.
    #[error("invalid contract at {0:#x}")]
    Contract(A),
    /// A structural, readiness or contract check failed.
    #[error("function {entry:#x}: {source:#}")]
    Path {
        /// Entry of the failing definition.
        entry: A,
        /// Indexed underlying error.
        source: typed_isa_core::PathError<F, crate::ReadyError<L, Violation<A, R>>>,
    },
    /// Recursion prevents bottom-up composition.
    #[error("recursive call graph")]
    Recursion,
    /// Nested frame depth exceeds the supported byte count.
    #[error("stack depth overflow at {0:#x}")]
    Overflow(A),
}

#[cfg(feature = "vr4300")]
/// VR4300 definition with untruncated PC and general registers.
pub type Vr4300Function<'a> = Function<'a, u64, vr4300::Instruction, vr4300::GeneralRegister>;
#[cfg(feature = "vr4300")]
/// VR4300 function-set failure in the selected FR mode.
pub type Vr4300Error = Error<u64, vr4300::SemanticError, vr4300::Location, vr4300::GeneralRegister>;
#[cfg(feature = "vr4300")]
/// Check all VR4300 definitions with the supplied SP alignment and Status.FR.
pub fn verify_vr4300(
    functions: &[Vr4300Function<'_>],
    alignment: u32,
    fr: vr4300::StatusFr,
) -> Result<Proof<u64>, Vr4300Error> {
    match fr {
        vr4300::StatusFr::Zero => verify::<vr4300::Vr4300Fr0>(functions, alignment),
        vr4300::StatusFr::One => verify::<vr4300::Vr4300Fr1>(functions, alignment),
    }
}

#[cfg(feature = "r5900")]
/// EE definition with 32-bit virtual PC and two 64-bit GPR halves.
pub type R5900Function<'a> = Function<'a, u32, r5900::Instruction, r5900::GeneralRegister>;
#[cfg(feature = "r5900")]
/// EE function-set failure.
pub type R5900Error = Error<u32, r5900::SemanticError, r5900::Location, r5900::GeneralRegister>;
#[cfg(feature = "r5900")]
/// Check all R5900 definitions with the supplied SP alignment.
pub fn verify_r5900(
    functions: &[R5900Function<'_>],
    alignment: u32,
) -> Result<Proof<u32>, R5900Error> {
    verify::<r5900::R5900>(functions, alignment)
}

type Checked<A, F, L, R> = Result<Proof<A>, Error<A, F, L, R>>;

fn verify<S: Machine>(
    functions: &[Function<'_, S::CodeLocation, S::Instruction, S::Reg>],
    alignment: u32,
) -> Checked<S::CodeLocation, S::SemanticError, S::Location, S::Reg> {
    if alignment < 4 || !alignment.is_power_of_two() || functions.iter().all(|f| f.code.is_none()) {
        return Err(Error::Configuration);
    }
    let mut entries = BTreeMap::new();
    let mut owners = BTreeMap::new();
    for f in functions {
        if !Into::<u64>::into(f.entry).is_multiple_of(4)
            || entries.insert(f.entry, f.contract).is_some()
        {
            return Err(Error::Inventory(f.entry));
        }
        if !f.contract.valid() || (f.code.is_none() && !f.indirect.is_empty()) {
            return Err(Error::Contract(f.entry));
        }
        for (pc, _) in f.code.unwrap_or_default() {
            if !Into::<u64>::into(*pc).is_multiple_of(4) || owners.insert(*pc, f.entry).is_some() {
                return Err(Error::Inventory(*pc));
            }
        }
    }
    for f in functions {
        if owners.get(&f.entry).copied() != f.code.map(|_| f.entry) {
            return Err(Error::Inventory(f.entry));
        }
    }
    let mut external = BTreeSet::new();
    let mut bodies = BTreeMap::new();
    for f in functions {
        let entry = f.entry;
        let Some(code) = f.code else {
            external.insert(entry);
            continue;
        };
        let mut indirect = Vec::new();
        for &(site, target) in f.indirect {
            let index = code
                .iter()
                .position(|(pc, _)| *pc == site)
                .ok_or(Error::Inventory(site))?;
            indirect.push((index, IndirectCall::Target(S::point(target))));
        }
        let routes = PathRoutes {
            local_jumps: &[],
            policy: PathPolicy {
                indirect: &indirect,
                refine: None,
            },
        };
        let local = RefCell::new(Local::new());
        paths::verify_pending::<S, _, _>(
            code,
            S::point(entry),
            Frame::new(),
            |a, b| a.join(b, &f.contract),
            None,
            paths::Edges::Routine(routes),
            |step, state| {
                let action =
                    state.step::<S>(&step, f, alignment, &entries, &mut local.borrow_mut())?;
                local.borrow_mut().observe(state.depth);
                Ok(action)
            },
        )
        .map_err(|source: ReadyPathError<S, _>| Error::Path { entry, source })?;
        bodies.insert(entry, local.into_inner());
    }
    let installed =
        super::installation::Inventory::capture::<S>(functions.iter().filter_map(|f| f.code));
    Proof::finish(bodies, external, installed).map_err(|error| match error {
        Failure::Overflow(entry) => Error::Overflow(entry),
        Failure::Recursion => Error::Recursion,
    })
}
