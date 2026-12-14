//! Verify conventions over a closed set of typed functions and explicit
//! external assumptions. This policy is separate from ordinary flow and
//! liveness. No callee behavior is inferred from an address or a name.
//!
//! Supply exact instruction inventories, each with a single entry. All
//! declarations are checked together, in any order. No recursion, unresolved
//! calls, tail calls, partial inventories or pending register results across
//! a boundary are admitted. A result is conditional on normal completion,
//! valid and disjoint code and stack placement, aligned entry SP, the
//! external contracts and the caller's non-stack store policy.

mod architecture;
mod contract;
mod graph;
mod stack;

pub use contract::Contract;
pub use graph::{Call, Proof, StackUsage};

use self::{architecture::Machine, contract::Bounds, stack::Frame};
use crate::{ReadyError, RegisterValue, RegisterValues, paths};
use psx_r3000a as psx;
use std::{cell::RefCell, collections::BTreeMap};
use typed_isa_core::{ControlAction, ControlTarget, PathAction, PathError, PathStep};

/// One definition, or an explicitly assumed external implementation.
pub struct Function<'a, I, L> {
    entry: u32,
    code: Option<&'a [(u32, I)]>,
    contract: Contract<'a, L>,
    scratch: u32,
    indirect: &'a [(u32, u32)],
}

impl<'a, I, L> Function<'a, I, L> {
    /// A typed body to check, including all of its branches and slots.
    pub fn new(entry: u32, code: &'a [(u32, I)], contract: Contract<'a, L>) -> Self {
        Self {
            entry,
            code: Some(code),
            contract,
            scratch: 0,
            indirect: &[],
        }
    }

    /// Assume this target honors its contract, balances SP and returns
    /// without a pending load. Its private stack usage is unknown.
    pub fn external(entry: u32, contract: Contract<'a, L>) -> Self {
        Self {
            entry,
            code: None,
            contract,
            scratch: 0,
            indirect: &[],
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

    /// Require each listed (call instruction address, target entry) pair
    /// to be a JALR through a distinct source linking R31, or a JSR.
    /// The source must hold this exact address on **every** arrival at
    /// the call, before the slot. Unlisted indirect calls are rejected.
    pub fn with_indirect_calls(mut self, sites: &'a [(u32, u32)]) -> Self {
        self.indirect = sites;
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
#[derive(Debug, thiserror::Error)]
pub enum Violation<L> {
    /// SP changed in an unsupported way, an access is out of bounds,
    /// the stack is unbalanced, or the call alignment is wrong.
    #[error("invalid stack adjustment, access or boundary at depth {0}")]
    Stack(u32),
    /// A store could clobber a protected word.
    #[error("unapproved store to {0:?}")]
    Store(L),
    /// No such function entry.
    #[error("undeclared callee {0:#010x}")]
    Target(u32),
    /// An unsupported transfer was used.
    #[error("unsupported transfer")]
    Transfer,
    /// A register-indirect call does not have the declared target on every path.
    #[error("unproved indirect callee at {0:#010x}")]
    Indirect(u32),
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
pub fn verify_psx(
    functions: &[Function<'_, psx::Instruction, psx::Location>],
    alignment: u32,
    allow: impl Fn(Store<'_, psx::Location>) -> bool,
) -> Result<Proof, Error<psx::SemanticError, psx::Location>> {
    verify::<psx::PsxR3000A>(functions, alignment, &[], allow)
}

/// Check SH-2 BSR, declared JSR and RTS through PR, with R15 as SP. Pass the required
/// alignment in bytes at each call. Use `|_| false` to forbid all stores
/// outside verified stack forms. Supports immediate SP adjustments and
/// paired longword pre-decrement and post-increment saves of GPRs, PR and SR.
pub fn verify_sh2(
    functions: &[Function<'_, sh2::Instruction, sh2::Location>],
    alignment: u32,
    allow: impl Fn(Store<'_, sh2::Location>) -> bool,
) -> Result<Proof, Error<sh2::SemanticError, sh2::Location>> {
    verify_sh2_with_literals(functions, alignment, &[], allow)
}

/// As [verify_sh2], supplying immutable, aligned big-endian longwords
/// to PC-relative MOV.L loads at their exact pool addresses. Literal
/// bytes must not overlap code. The caller establishes their contents
/// throughout execution, including disjointness from all possible writes.
pub fn verify_sh2_with_literals(
    functions: &[Function<'_, sh2::Instruction, sh2::Location>],
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    allow: impl Fn(Store<'_, sh2::Location>) -> bool,
) -> Result<Proof, Error<sh2::SemanticError, sh2::Location>> {
    verify::<sh2::Sh2>(functions, alignment, literals, allow)
}

struct Policy<'a, L, A> {
    entries: BTreeMap<u32, &'a Contract<'a, L>>,
    literals: BTreeMap<u32, u32>,
    alignment: u32,
    allow: A,
}

fn verify<S: Machine>(
    functions: &[Function<'_, S::Instruction, S::Location>],
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    allow: impl Fn(Store<'_, S::Location>) -> bool,
) -> Result<Proof, Error<S::SemanticError, S::Location>> {
    if alignment < 4 || !alignment.is_power_of_two() || functions.iter().all(|f| f.code.is_none()) {
        return Err(Error::Configuration);
    }
    let mut entries = BTreeMap::new();
    let mut owners = BTreeMap::new();
    let mut bounds = Bounds::default();
    let registers = S::registers();
    for f in functions {
        if !f.entry.is_multiple_of(S::WIDTH) || entries.insert(f.entry, &f.contract).is_some() {
            return Err(Error::Inventory(f.entry));
        }
        if !f.contract.valid::<S>(&registers, &mut bounds) {
            return Err(Error::Contract(f.entry));
        }
        for (pc, _) in f.code.unwrap_or_default() {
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
    for &(at, bytes) in literals {
        if !at.is_multiple_of(4)
            || (at..=(at | 3)).any(|p| owners.contains_key(&p) || entries.contains_key(&p))
            || pool.insert(at, u32::from_be_bytes(bytes)).is_some()
        {
            return Err(Error::Inventory(at));
        }
    }
    let policy = Policy {
        entries,
        literals: pool,
        alignment,
        allow,
    };
    let mut graph = graph::Graph::default();
    for f in functions {
        let entry = f.entry;
        let Some(code) = f.code else {
            if !f.indirect.is_empty() || f.scratch != 0 {
                return Err(Error::Contract(entry));
            }
            graph.assume(entry);
            continue;
        };
        let mut resolved = Vec::with_capacity(f.indirect.len());
        for &(site, target) in f.indirect {
            let index = code
                .iter()
                .position(|(pc, _)| *pc == site)
                .ok_or(Error::Inventory(site))?;
            resolved.push((index, target));
        }
        let frame = Frame::new::<S>(&registers, &f.contract);
        // The observation is idempotent. It never influences a path
        // decision. Revisited slots record the same edge and depth.
        let usage = RefCell::new(graph::Local::default());
        paths::verify_pending::<S, _, _>(
            code,
            entry,
            frame,
            |a, b| a.join(b, &bounds),
            Some(&registers),
            &resolved,
            |step, frame| {
                let action = frame.step::<S>(&step, f, &policy, &usage)?;
                usage.borrow_mut().observe(frame.depth());
                Ok(action)
            },
        )
        .map_err(|source| Error::Path { entry, source })?;
        graph.add(entry, usage.into_inner());
    }
    graph.finish()
}

impl<L: Copy + Eq> Frame<L> {
    fn step<S: Machine<Location = L>>(
        &mut self,
        step: &PathStep<'_, S>,
        function: &Function<'_, S::Instruction, L>,
        policy: &Policy<'_, L, impl Fn(Store<'_, L>) -> bool>,
        usage: &RefCell<graph::Local>,
    ) -> Result<PathAction, Violation<L>> {
        // The return target is sampled by the owner, not by its slot.
        if S::is_return(step.instruction) && self.values.get(&S::LINK) != identity(S::LINK) {
            return Err(Violation::Link);
        }
        let indirect =
            S::call_register(step.instruction).and_then(|l| self.values.get(&l).constant());
        self.apply::<S>(step, function, &policy.literals, &policy.allow)?;
        if let Some(transfer) = self.transfer.take() {
            if step.slot_owner.is_none() {
                return Err(Violation::Transfer);
            }
            match transfer {
                Transfer::Call {
                    site,
                    target,
                    resume,
                } => {
                    if self.values.get(&S::LINK) != RegisterValue::Constant(resume) {
                        return Err(Violation::Link);
                    }
                    let callee = policy
                        .entries
                        .get(&target)
                        .ok_or(Violation::Target(target))?;
                    let depth = self.depth();
                    if !depth.is_multiple_of(policy.alignment)
                        || callee.stack_arguments > depth + function.contract.stack_arguments
                    {
                        return Err(Violation::Stack(depth));
                    }
                    self.resume::<S>(target, callee, function.scratch)?;
                    usage.borrow_mut().call(Call {
                        site,
                        target,
                        depth,
                    });
                    Ok(PathAction::ResumeCall)
                }
                Transfer::Return => {
                    self.check_exit(&function.contract)?;
                    Ok(PathAction::Exit)
                }
            }
        } else {
            match &step.semantics.control_flow.action {
                ControlAction::LinkedTransfer {
                    target,
                    return_site,
                } => {
                    let site = *step.point;
                    let target = match target {
                        ControlTarget::Direct(p) if S::is_call(step.instruction) => *p,
                        ControlTarget::Indirect(_) => indirect
                            .filter(|&p| function.indirect.contains(&(site, p)))
                            .ok_or(Violation::Indirect(site))?,
                        _ => return Err(Violation::Transfer),
                    };
                    self.transfer = Some(Transfer::Call {
                        site,
                        target,
                        resume: *return_site,
                    });
                }
                _ if S::is_return(step.instruction) => self.transfer = Some(Transfer::Return),
                _ => {}
            }
            Ok(PathAction::Continue)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transfer {
    Call { site: u32, target: u32, resume: u32 },
    Return,
}

fn identity<L>(base: L) -> RegisterValue<L> {
    RegisterValue::EntryOffset { base, offset: 0 }
}
