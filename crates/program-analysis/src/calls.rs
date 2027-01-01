#![cfg_attr(
    feature = "sm83-core",
    doc = "See [sm83] for byte-addressed stacks and inline hooks.\n"
)]
//! The word-oriented checks verify conventions over a closed set of typed functions and explicit
//! external assumptions. This policy is separate from ordinary flow and
//! liveness. No callee behavior is inferred from an address or a name.
//!
//! Supply exact instruction inventories, each with a single entry. All
//! declarations are checked together, in any order. Concrete call cycles,
//! undeclared calls, implicit tail calls, partial inventories and pending
//! results across a boundary are rejected. Explicit detour exits require
//! [Function::with_exit_jumps]. A result is conditional on normal completion,
//! valid and disjoint code and stack placement, aligned entry SP, the
//! external contracts and the caller's non-stack store policy.

pub mod aliases;
#[cfg(feature = "allegrex-core")]
mod allegrex;
#[cfg(feature = "allegrex-core")]
pub use allegrex::{verify_allegrex, verify_allegrex_with_words};
mod architecture;
#[cfg(any(feature = "psx-r3000a", feature = "sh2", feature = "sh4"))]
pub(crate) mod arms;
mod comparison;
mod contract;
mod cursor;
mod dependencies;
#[cfg(feature = "field-routines")]
mod field_routines;
mod fields;
mod graph;
mod guard;
mod installation;
pub mod limits;
mod memory;
mod region;
#[cfg(feature = "field-routines")]
mod routes;
#[cfg(feature = "sh4")]
mod setup;
#[cfg(feature = "sm83-core")]
pub mod sm83;
mod stack;
pub mod storage;
#[cfg(feature = "sh4-core")]
mod superh4;
mod transfer;
#[cfg(any(feature = "vr4300", feature = "r5900"))]
pub mod wide;
pub mod word_writes;
mod words;

pub use contract::Contract;
pub use dependencies::StackUsage;
/// A word-profile call with u32 site and target, including unannotated
/// struct literals. Depth counts bytes live after the slot.
pub type Call = dependencies::Call<u32>;
pub use fields::FieldRead;
#[cfg(feature = "field-routines")]
pub use fields::FieldUpdate;
pub use graph::{CallbackCall, Proof};
#[cfg(feature = "allegrex-core")]
pub use region::verify_allegrex_region;
#[cfg(feature = "psx-r3000a-core")]
pub use region::verify_psx_region;
#[cfg(feature = "sh2-core")]
pub use region::verify_sh2_region;
#[cfg(feature = "sh4-core")]
pub use region::verify_sh4_region;
pub use region::{Region, RegionProof};
#[cfg(feature = "field-routines")]
pub use routes::{ComparisonLoad, ComparisonRoutes, FieldInput, FieldRoutes, RouteError};
#[cfg(feature = "sh4")]
pub use setup::{
    SetupError, Sh4CallSetup, Sh4InitializedCall, Sh4Input, Sh4Integer, verify_sh4_call_setups,
    verify_sh4_initialized_calls,
};
#[cfg(feature = "sh4-core")]
pub use superh4::{verify_sh4_with_literals, verify_sh4_with_words};
pub use words::{Callback, Inputs, Origin, Permit, WordContract, WordProof, WordStore};

use self::{architecture::Machine, contract::Bounds, stack::Frame, transfer::Transfer};
use crate::{ReadyError, RegisterValue, RegisterValues, paths};
#[cfg(feature = "psx-r3000a-core")]
use psx_r3000a as psx;
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
};
use typed_isa_core::{IndirectCall, PathError, PathRoutes};
use words::Observations;

/// One definition, or an explicitly assumed external implementation.
#[derive(Clone)]
pub struct Function<'a, I, L> {
    entry: u32,
    code: Option<&'a [(u32, I)]>,
    // Only the region checker can supply a root with no subroutine return.
    continuation: Option<u32>,
    contract: Contract<'a, L>,
    scratch: u32,
    indirect: &'a [(u32, u32)],
    local_jumps: &'a [(u32, u32)],
    exit_jumps: &'a [(u32, u32)],
    words: WordContract<'a, L>,
    callbacks: &'a [Callback<'a, L>],
    captures: &'a [(u32, u32)],
    cursors: &'a [(L, L, u32)],
    reads: &'a [FieldRead<'a, L>],
    #[cfg(feature = "field-routines")]
    claims: field_routines::Claims<'a>,
}

#[cfg(feature = "field-routines")]
impl<'a, I, L> Function<'a, I, L> {
    /// Require straight-line [FieldUpdate]s of words named by [FieldRead]s.
    #[must_use]
    pub fn with_field_updates(mut self, updates: &'a [FieldUpdate]) -> Self {
        self.claims.updates = updates;
        self
    }

    /// Check SuperH first destinations for every word of each [FieldInput].
    ///
    /// Pair each input with a [FieldRead]. An [updated word](FieldInput::Updated)
    /// also requires a [FieldUpdate]. Pass the completed function to
    /// `verify_sh2` or `verify_sh4_with_literals`. [RouteError::Mismatch]
    /// identifies a tested word and the two destinations.
    #[cfg_attr(
        feature = "sh4-core",
        doc = concat!(
            "\n# SH-4 example\n\n",
            "Check the loaded mode and the incremented counter against independent ranges, ",
            "then invert a branch and change the comparison.\n\n```rust\n",
            include_str!("../examples/checked_field_routes.rs"),
            "\n```"
        )
    )]
    #[must_use]
    pub fn with_field_routes(mut self, routes: &'a [FieldRoutes<'a>]) -> Self {
        self.claims.routes = routes;
        self
    }

    /// Check the first destination for every ordering of two independently
    /// loaded SuperH values. The caller verifies both effective addresses.
    /// See [ComparisonRoutes] for the admitted operations and assumptions.
    #[cfg_attr(
        feature = "sh4-core",
        doc = concat!(
            "\n# SH-4 example\n\n",
            "Check a strict comparison and identify an equality case ",
            "that takes the wrong branch.\n\n```rust\n",
            include_str!("../examples/checked_comparison.rs"),
            "\n```"
        )
    )]
    #[must_use]
    pub fn with_comparison_routes(mut self, routes: &'a [ComparisonRoutes]) -> Self {
        self.claims.comparisons = routes;
        self
    }
}

impl<'a, I, L> Function<'a, I, L> {
    /// A typed body to check, including all of its branches and slots.
    pub fn new(entry: u32, code: &'a [(u32, I)], contract: Contract<'a, L>) -> Self {
        Self {
            code: Some(code),
            ..Self::external(entry, contract)
        }
    }

    /// Assume this target honors its contract, balances SP and returns
    /// without a pending load. Its private stack usage is unknown.
    pub fn external(entry: u32, contract: Contract<'a, L>) -> Self {
        Self {
            entry,
            code: None,
            continuation: None,
            contract,
            scratch: 0,
            indirect: &[],
            local_jumps: &[],
            exit_jumps: &[],
            words: WordContract::default(),
            callbacks: &[],
            captures: &[],
            cursors: &[],
            reads: &[],
            #[cfg(feature = "field-routines")]
            claims: Default::default(),
        }
    }

    /// At every call, forget the first `bytes` bytes of the live private
    /// frame (clipped at entry SP), in addition to the callee's argument area.
    /// Use this when passing pointers to local scratch buffers. This
    /// discards facts only. It never grants space to a callee.
    pub fn with_scratch(mut self, bytes: u32) -> Self {
        self.scratch = bytes;
        self
    }

    /// Track (pointer, index, stride in bytes) relations for this body.
    /// These are queries, never assumed input bounds. Infer the base from
    /// simultaneous constants. Keep the relation only across proved
    /// increments and matching joins. Each pointer is unique and cannot
    /// also serve as an index. Strides must be nonzero.
    pub fn with_cursors(mut self, cursors: &'a [(L, L, u32)]) -> Self {
        self.cursors = cursors;
        self
    }

    /// Check the address and reaching definition of each [FieldRead].
    /// This requires a checked body and does not assume any field value.
    pub fn with_field_reads(mut self, reads: &'a [FieldRead<'a, L>]) -> Self {
        self.reads = reads;
        self
    }

    /// Require each listed (call instruction address, target entry) pair
    /// to be a JALR through a distinct source linking R31, or a JSR.
    /// The source must hold this exact address on **every** arrival at
    /// the call, before the slot. Unlisted indirect calls are rejected.
    pub fn with_indirect_calls(mut self, sites: &'a [(u32, u32)]) -> Self {
        self.indirect = sites;
        self
    }

    /// Follow non-linking register jumps inside this definition. Each
    /// (owner, destination) pair must resolve exactly before the delay slot.
    /// Both endpoints are instruction addresses in this same body.
    pub fn with_local_jumps(mut self, sites: &'a [(u32, u32)]) -> Self {
        self.local_jumps = sites;
        self
    }

    /// Declare exact (owner, external continuation) detour exits. Require
    /// balanced SP, restored link and all output guarantees after the slot.
    /// This definition cannot be used as a returning callee. The caller
    /// establishes the continuation's identity and required entry state.
    pub fn with_exit_jumps(mut self, sites: &'a [(u32, u32)]) -> Self {
        self.exit_jumps = sites;
        self
    }

    /// Declare word effects to check in this definition or assume for an
    /// external. Use `verify_psx_with_words`, `verify_allegrex_with_words`,
    /// `verify_sh2_with_words` or `verify_sh4_with_words`.
    pub fn with_words(mut self, words: WordContract<'a, L>) -> Self {
        self.words = words;
        self
    }

    /// Admit explicitly guarded external calls in addition to any exact
    /// indirect targets. No owner can appear in both lists.
    pub fn with_callbacks(mut self, callbacks: &'a [Callback<'a, L>]) -> Self {
        self.callbacks = callbacks;
        self
    }

    /// Name the entry word returned by a concrete call, even when its
    /// contents were previously unknown. Each pair is (call site, word).
    /// A site can capture one word. Repeated calls invalidate old copies.
    pub fn with_captures(mut self, captures: &'a [(u32, u32)]) -> Self {
        self.captures = captures;
        self
    }
}

/// A store outside the recognized stack forms. Accepting this store
/// asserts that it cannot overwrite code or any protected stack word,
/// including in callers. The policy must be deterministic, valid for
/// every represented input, and reject unproved aliases.
pub struct Store<'a, L> {
    /// Function entry.
    pub entry: u32,
    /// Address of the writing instruction.
    pub pc: u32,
    /// Symbolic memory location from the profile.
    pub location: &'a L,
    /// Register facts for the access operands. Do not consult unrelated
    /// registers, which can still have pending results.
    pub before: &'a RegisterValues<L>,
}

/// A failed call, frame or return obligation.
///
/// With only core profiles, allow for additional diagnostics when
/// another dependency enables `field-routines`.
#[cfg_attr(not(feature = "field-routines"), non_exhaustive)]
#[derive(Debug, thiserror::Error)]
pub enum Violation<L> {
    /// A word load did not read the declared field into the named register.
    #[error("word load at {0:#010x} into {1:?} expected entry {2:?} {3:+#x}, found {4:?}")]
    Field(u32, L, L, i32, Option<RegisterValue<L>>),
    /// A required consumer did not read this load's unchanged result.
    #[error("at {0:#010x} expected {1:?} from field load at {2:#010x}")]
    FieldUse(u32, L, u32),
    /// A field update has an unsupported operation, entry or store.
    #[error("invalid field update at {0:#010x}: {1}")]
    #[cfg(feature = "field-routines")]
    FieldUpdate(u32, &'static str),
    /// The accumulated signed change does not match the declared change.
    #[error("field update at {0:#010x} expected delta {1:+}, found {2:+}")]
    #[cfg(feature = "field-routines")]
    FieldDelta(u32, i32, i32),
    /// SP changed in an unsupported way, an access is out of bounds,
    /// the stack is unbalanced, or the call alignment is wrong.
    #[error("invalid stack adjustment, access or boundary at depth {0}")]
    Stack(u32),
    /// A store could clobber a protected word.
    #[error("unapproved store to {0:?}")]
    Store(L),
    /// A tracked word no longer has its promised origin.
    #[error("unproved contents of writable word {0:#010x}")]
    Word(u32),
    /// The target did not come from the declared word and nonzero arm.
    #[error("unproved guarded callback at {0:#010x}")]
    Callback(u32),
    /// The guarded invocation did not establish an input bound.
    #[error("unproved input {1:?} at callback site {0:#010x}")]
    CallbackArgument(u32, L),
    /// A named capture is not returned by this callee.
    #[error("invalid word capture at {0:#010x}")]
    Capture(u32),
    /// No returning function with that entry.
    #[error("undeclared callee or detour at {0:#010x}")]
    Target(u32),
    /// An unsupported transfer was used.
    #[error("unsupported transfer")]
    Transfer,
    /// A register-indirect call does not have the declared target on every path.
    #[error("unproved indirect callee at {0:#010x}")]
    Indirect(u32),
    /// A non-linking register jump did not have its declared destination.
    #[error("unproved indirect jump at {0:#010x}")]
    Jump(u32),
    /// The link was not established at a call or restored before a return.
    #[error("unproved return address")]
    Link,
    /// A caller has not established a callee precondition.
    #[error("unproved input {1:?} for callee {0:#010x}")]
    Argument(u32, L),
    /// A preserved register no longer holds its entry value.
    #[error("unproved preservation of {0:?}")]
    Preservation(L),
    /// A promised caller-frame word does not hold its register's entry value.
    #[error("unproved save of {1:?} at entry SP + {0}")]
    Save(u32, L),
    /// The return value might not meet its declared guarantee.
    #[error("unproved result in {0:?}")]
    Result(L),
}

/// No proof is issued on any failure.
///
/// The available diagnostics depend on the selected CPU and routine
/// features. Keep a fallback when matching errors across configurations.
#[cfg_attr(not(feature = "field-routines"), non_exhaustive)]
#[derive(Debug, thiserror::Error)]
pub enum Error<F, L> {
    /// No definitions, or invalid call alignment.
    #[error("expected definitions and a power-of-two stack alignment of at least four bytes")]
    Configuration,
    /// Duplicate, misaligned or conflicting code ownership.
    #[error("invalid or overlapping function inventory at {0:#010x}")]
    Inventory(u32),
    /// Invalid, duplicate, conflicting or unsupported contract location or bound.
    #[error("invalid function contract at {0:#010x}")]
    Contract(u32),
    /// A SuperH first destination could not be proved.
    #[error(transparent)]
    #[cfg(feature = "field-routines")]
    Route(#[from] RouteError),
    /// A required call argument or field could not be proved.
    #[error(transparent)]
    #[cfg(feature = "sh4")]
    Setup(#[from] SetupError),
    /// A structural, readiness or function-specific check failed.
    #[error("function {entry:#010x}: {source:#}")]
    Path {
        /// Address of the failed definition.
        entry: u32,
        /// Underlying path failure, indexed in that function's inventory.
        source: PathError<F, ReadyError<L, Violation<L>>>,
    },
    /// The internal call graph contains a cycle.
    #[error("recursive call graph")]
    Recursion,
    /// Nested depth overflows the supported stack extent.
    #[error("stack depth overflow at {0:#010x}")]
    Overflow(u32),
}

/// Check PSX JAL, declared JALR and JR through R31, with R29 as SP. Pass the required
/// alignment in bytes at each call. Use `|_| false` to forbid all stores
/// outside verified stack forms. The stack grows down, with signed ADDIU
/// adjustments and ordinary byte, halfword and word accesses through SP.
#[cfg(feature = "psx-r3000a-core")]
pub fn verify_psx(
    functions: &[Function<'_, psx::Instruction, psx::Location>],
    alignment: u32,
    allow: impl Fn(Store<'_, psx::Location>) -> bool,
) -> Result<Proof, Error<psx::SemanticError, psx::Location>> {
    verify::<psx::PsxR3000A>(functions, alignment, &[], None, |s| ordinary(allow(s)))
        .map(|p| p.graph)
}

/// Check SH-2 BSR, declared JSR and RTS through PR, with R15 as SP. Pass the required
/// alignment in bytes at each call. Use `|_| false` to forbid all stores
/// outside verified stack forms. Supports immediate SP adjustments and
/// paired longword pre-decrement and post-increment saves of GPRs, PR and SR.
/// Plain and displaced MOV.L can use R15 or a proven frame pointer.
/// The entire aligned word must be live or explicitly declared at entry.
#[cfg(feature = "sh2-core")]
pub fn verify_sh2(
    functions: &[Function<'_, sh2::Instruction, sh2::Location>],
    alignment: u32,
    allow: impl Fn(Store<'_, sh2::Location>) -> bool,
) -> Result<Proof, Error<sh2::SemanticError, sh2::Location>> {
    verify_sh2_with_literals(functions, alignment, &[], allow)
}

/// As `verify_sh2`, supplying immutable, aligned big-endian longwords
/// to PC-relative MOV.L loads at their exact pool addresses. Literal
/// bytes must not overlap code. The caller establishes their contents
/// throughout execution, including disjointness from all possible writes.
#[cfg(feature = "sh2-core")]
pub fn verify_sh2_with_literals(
    functions: &[Function<'_, sh2::Instruction, sh2::Location>],
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    allow: impl Fn(Store<'_, sh2::Location>) -> bool,
) -> Result<Proof, Error<sh2::SemanticError, sh2::Location>> {
    verify::<sh2::Sh2>(functions, alignment, literals, None, |s| ordinary(allow(s)))
        .map(|p| p.graph)
}

fn ordinary(allowed: bool) -> Permit {
    if allowed {
        Permit::Disjoint
    } else {
        Permit::Reject
    }
}

/// As [verify_psx], with aligned immutable little-endian literals, distinct
/// writable words and explicit store permissions. Track LW/SW, including
/// exchanges in return slots. Only LW at an exact literal address imports
/// its value. The caller establishes these bytes and their immutability.
/// An external callback requires BEQ against zero on the loaded register
/// and JALR on the guarded fallthrough. The caller owns physical aliases
/// and must account for asynchronous interference and reentrant writes.
#[cfg(feature = "psx-r3000a-core")]
pub fn verify_psx_with_words(
    functions: &[Function<'_, psx::Instruction, psx::Location>],
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    words: &[u32],
    allow: impl Fn(Store<'_, psx::Location>) -> Permit,
) -> Result<WordProof<psx::Location>, Error<psx::SemanticError, psx::Location>> {
    verify::<psx::PsxR3000A>(functions, alignment, literals, Some(words), allow)
}

/// As [verify_sh2_with_literals], with the same word obligations as
/// `verify_psx_with_words`. Use register-indirect MOV.L. A guarded JSR
/// requires TST Rn,Rn followed immediately by BT or BT/S to skip zero.
/// Writable words must be separate from immutable literal pools.
#[cfg(feature = "sh2-core")]
pub fn verify_sh2_with_words(
    functions: &[Function<'_, sh2::Instruction, sh2::Location>],
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    words: &[u32],
    allow: impl Fn(Store<'_, sh2::Location>) -> Permit,
) -> Result<WordProof<sh2::Location>, Error<sh2::SemanticError, sh2::Location>> {
    verify::<sh2::Sh2>(functions, alignment, literals, Some(words), allow)
}

#[derive(Clone, Copy)]
struct Summary<'a, L> {
    contract: Contract<'a, L>,
    words: WordContract<'a, L>,
}

struct Policy<'a, L, A> {
    entries: BTreeMap<u32, Summary<'a, L>>,
    detours: BTreeSet<u32>,
    literals: BTreeMap<u32, [u8; 4]>,
    words: BTreeSet<u32>,
    stores: RefCell<aliases::Stores>,
    observations: Option<RefCell<Observations<L>>>,
    alignment: u32,
    allow: A,
}

type Verified<F, L> = Result<WordProof<L>, Error<F, L>>;

fn verify<S: Machine>(
    functions: &[Function<'_, S::Instruction, S::Location>],
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    words: Option<&[u32]>,
    allow: impl Fn(Store<'_, S::Location>) -> Permit,
) -> Verified<S::SemanticError, S::Location> {
    verify_observed::<S>(
        functions,
        alignment,
        literals,
        words,
        allow,
        |_, _, _, _| {},
    )
}

fn verify_observed<S: Machine>(
    functions: &[Function<'_, S::Instruction, S::Location>],
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    words: Option<&[u32]>,
    allow: impl Fn(Store<'_, S::Location>) -> Permit,
    observe: impl Fn(
        u32,
        &[(u32, S::Instruction)],
        &typed_isa_core::PathStep<'_, S>,
        &RegisterValues<S::Location>,
    ),
) -> Verified<S::SemanticError, S::Location> {
    if alignment < 4 || !alignment.is_power_of_two() || functions.iter().all(|f| f.code.is_none()) {
        return Err(Error::Configuration);
    }
    let mut entries = BTreeMap::new();
    let mut owners = BTreeMap::new();
    let mut bounds = Bounds::default();
    let registers = S::registers();
    let mut tracked = BTreeSet::new();
    for &w in words.unwrap_or_default() {
        if !w.is_multiple_of(4) || !tracked.insert(w) {
            return Err(Error::Inventory(w));
        }
    }
    for f in functions {
        let summary = Summary {
            contract: f.contract,
            words: f.words,
        };
        if !f.entry.is_multiple_of(S::WIDTH) || entries.insert(f.entry, summary).is_some() {
            return Err(Error::Inventory(f.entry));
        }
        if !f.contract.valid::<S>(&registers, &mut bounds)
            || !cursor::Cursor::valid::<S>(f.cursors, &registers)
            || !f.words.valid::<S>(&f.contract, &registers, &tracked)
        {
            return Err(Error::Contract(f.entry));
        }
        for cb in f.callbacks {
            let effects = WordContract {
                preserves: cb.preserves,
                ..Default::default()
            };
            if !tracked.contains(&cb.word)
                || !cb.contract.valid::<S>(&registers, &mut bounds)
                || !effects.valid::<S>(&cb.contract, &registers, &tracked)
            {
                return Err(Error::Contract(f.entry));
            }
        }
        for (pc, op) in f.code.unwrap_or_default() {
            if let Some(test) = S::comparison(op, None) {
                bounds.limit(test.limit);
            }
            if !pc.is_multiple_of(S::WIDTH) || owners.insert(*pc, f.entry).is_some() {
                return Err(Error::Inventory(*pc));
            }
        }
    }
    for &entry in entries.keys() {
        if owners.get(&entry).is_some_and(|owner| *owner != entry) {
            return Err(Error::Inventory(entry));
        }
    }
    let mut pool = BTreeMap::new();
    for &w in &tracked {
        if (w..=w | 3).any(|p| owners.contains_key(&p) || entries.contains_key(&p)) {
            return Err(Error::Inventory(w));
        }
    }
    for &(at, bytes) in literals {
        if !at.is_multiple_of(4)
            || tracked.contains(&at)
            || (at..=(at | 3)).any(|p| owners.contains_key(&p) || entries.contains_key(&p))
            || pool.insert(at, bytes).is_some()
        {
            return Err(Error::Inventory(at));
        }
    }
    for next in functions.iter().filter_map(|f| f.continuation) {
        if owners.contains_key(&next)
            || entries.contains_key(&next)
            || pool.contains_key(&(next & !3))
        {
            return Err(Error::Inventory(next));
        }
    }
    let policy = Policy {
        entries,
        detours: functions
            .iter()
            .filter(|f| !f.exit_jumps.is_empty() || f.continuation.is_some())
            .map(|f| f.entry)
            .collect(),
        literals: pool,
        words: tracked,
        stores: RefCell::default(),
        observations: words.map(|_| RefCell::new(Observations::default())),
        alignment,
        allow,
    };
    let mut graph = graph::Graph::default();
    for f in functions {
        let entry = f.entry;
        let Some(code) = f.code else {
            if !f.indirect.is_empty()
                || !f.local_jumps.is_empty()
                || !f.exit_jumps.is_empty()
                || !f.callbacks.is_empty()
                || !f.captures.is_empty()
                || !f.cursors.is_empty()
                || !f.reads.is_empty()
                || f.scratch != 0
            {
                return Err(Error::Contract(entry));
            }
            #[cfg(feature = "field-routines")]
            if !f.claims.is_empty() {
                return Err(Error::Contract(entry));
            }
            graph.assume(entry);
            continue;
        };
        let owns = |pc| owners.get(&pc) == Some(&entry);
        if !fields::valid::<S>(f.reads, &registers, owns) {
            return Err(Error::Contract(entry));
        }
        #[cfg(feature = "field-routines")]
        if !f.claims.valid_updates(f.reads, owns) {
            return Err(Error::Contract(entry));
        }
        let mut local_jumps = Vec::with_capacity(f.local_jumps.len());
        let mut seen = BTreeSet::new();
        for &(site, target) in f.local_jumps.iter().chain(f.exit_jumps) {
            let Some(index) = code
                .iter()
                .position(|(pc, op)| *pc == site && S::jump_register(op).is_some())
            else {
                return Err(Error::Inventory(site));
            };
            if !seen.insert(site) || !target.is_multiple_of(S::WIDTH) {
                return Err(Error::Inventory(site));
            }
            if f.local_jumps.contains(&(site, target)) {
                if owners.get(&target) != Some(&entry) {
                    return Err(Error::Inventory(target));
                }
                local_jumps.push((index, S::point(target)));
            } else if owners.contains_key(&target)
                || policy.entries.contains_key(&target)
                || policy.literals.contains_key(&(target & !3))
                || policy.words.contains(&(target & !3))
            {
                return Err(Error::Inventory(target));
            }
        }
        let mut resolved = Vec::with_capacity(f.indirect.len() + f.callbacks.len());
        for (site, target) in f
            .indirect
            .iter()
            .map(|&(p, t)| (p, IndirectCall::Target(S::point(t))))
            .chain(
                f.callbacks
                    .iter()
                    .map(|cb| (cb.site, IndirectCall::External)),
            )
        {
            let index = code
                .iter()
                .position(|(pc, _)| *pc == site)
                .ok_or(Error::Inventory(site))?;
            resolved.push((index, target));
        }
        for (i, &(site, word)) in f.captures.iter().enumerate() {
            if !policy.words.contains(&word)
                || owners.get(&site) != Some(&entry)
                || f.captures[..i].iter().any(|&(p, _)| p == site)
                || !code.iter().any(|(pc, op)| {
                    *pc == site && (S::is_call(op) || S::call_register(op).is_some())
                })
            {
                return Err(Error::Contract(entry));
            }
        }
        let frame = Frame::new::<S>(&registers, &f.contract, &policy.words, f.cursors);
        // The observation is idempotent. It never influences a path
        // decision. Revisited slots record the same edge and depth.
        let usage = RefCell::new(graph::Local::default());
        #[cfg(feature = "field-routines")]
        let routes = RefCell::new(routes::checks::<S>(f)?);
        let refine = |src: usize, dst: usize, frame: &mut Frame<S::Location>| {
            frame.refine(code[src].0, code[dst].0);
        };
        let edges = match f.continuation {
            Some(next) => paths::Edges::Fallthrough(S::point(next)),
            None => paths::Edges::Routine(PathRoutes {
                local_jumps: &local_jumps,
                policy: typed_isa_core::PathPolicy {
                    indirect: &resolved,
                    refine: Some(&refine),
                },
            }),
        };
        paths::verify_pending::<S, _, _>(
            code,
            S::point(entry),
            frame,
            |a, b| a.join(b, &bounds),
            Some(&registers),
            edges,
            |step, frame| {
                observe(entry, code, &step, &frame.values);
                #[cfg(feature = "field-routines")]
                for route in routes.borrow_mut().iter_mut() {
                    route.observe::<S>(code, &step, frame);
                }
                let action = frame.step::<S>(&step, f, &policy, &usage)?;
                usage.borrow_mut().observe(frame.depth());
                if f.continuation.is_some() && step.successors.is_empty() {
                    // The path checker accepts only ordinary fallthrough here.
                    frame.check_exit(&f.contract)?;
                    return Ok(typed_isa_core::PathAction::Exit);
                }
                Ok(action)
            },
        )
        .map_err(|source| Error::Path { entry, source })?;
        #[cfg(feature = "field-routines")]
        for route in routes.into_inner() {
            route.verify(entry)?;
        }
        graph.add(entry, usage.into_inner());
    }
    let layout = storage::Layout::new(functions, &owners, S::WIDTH, &policy);
    let installed = installation::Inventory::capture::<S>(functions.iter().filter_map(|f| f.code));
    let mut graph = graph.finish(layout, installed, policy.literals)?;
    let observations = if let Some(log) = policy.observations {
        let log = log.into_inner();
        // Keep the scope, validated site owners and stores together even
        // when the public graph is moved out of the word proof.
        graph.tracked = Some(word_writes::Inventory::new(policy.words, &owners, &log));
        log
    } else {
        Observations::default()
    };
    Ok(WordProof {
        graph,
        observations,
    })
}

fn identity<L>(base: L) -> RegisterValue<L> {
    RegisterValue::EntryOffset { base, offset: 0 }
}
