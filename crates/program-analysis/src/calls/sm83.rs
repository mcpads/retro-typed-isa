//! Byte origins on the SM83 stack, across direct calls and restarts.
//!
//! Supply exact instruction starts in one mapped address space. A banked
//! caller checks the selected bank, the restart vector and the callee's
//! interface separately. This policy assumes normal return, a disjoint,
//! nonwrapping stack, and no asynchronous changes.
//!
//! Start with [verify] for stack and register origins, [verify_with_writes]
//! for mandatory direct stores or [verify_with_write_arms] for different
//! obligations at each exit. Use the returned [Proof] to check individual
//! intervals. The [buffer example](Proof::verify_word_packing) also checks
//! a counted fill and the initial output cursor. To check all stores
//! in a sequence of loops, see [Proof::verify_counted_stores].
//! For a caller-defined policy, inspect [Proof::instructions]. For consecutive
//! tags and padding, use [Proof::verify_padded_prefix].
//! The [mapping example](Proof::verify_mapped_copy) checks both the
//! accepted inputs and the bytes written by a second loop.

mod arms;
mod counted;
mod frame;
mod guard;
mod mapping;
mod packing;
mod prefix;
mod stores;
mod word;

use super::installation::{Encoding, Inventory};
use crate::writes::{self, RequiredWrites};
use ::sm83::{Instruction, MemoryAddress, Sm83};
pub use arms::WriteArm;
pub use counted::CopyLoop;
pub use frame::{Frame, Origin};
pub use guard::{GuardError, Step};
pub use packing::{PackedWord, PackingError};
pub use prefix::PaddedWords;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
};
pub use stores::StoreLoop;
use typed_isa_core::{ControlAction, ControlTarget, FlowGraph, PathAction, PathError};

/// Assumptions for a single external CALL or RST, including its return.
#[derive(Debug, Clone, Copy)]
pub struct Call {
    /// Instruction address, distinct from the target and return site.
    pub site: u16,
    /// Direct destination of the instruction, e.g. 0 for RST $00.
    pub target: u16,
    /// Bytes the callee can replace starting at the caller's pre-call SP.
    /// The rest of the frame must survive. Every register is a fresh result.
    pub stack_results: u16,
}

/// Independent declarations for a placed body. Offsets count bytes from
/// entry SP, with the least significant byte of each pushed word first.
#[derive(Debug, Default)]
pub struct Contract<'a> {
    /// Number of visible incoming bytes, including any saved return address.
    pub stack_bytes: u16,
    /// Offset of the return word that RET must consume. Omit for inline code.
    pub return_offset: Option<u16>,
    /// Entry bytes that may be overwritten. Neither return byte is eligible.
    pub writable: &'a [u16],
    /// Exact inventory of reachable external calls.
    pub calls: &'a [Call],
    /// Required direct exits, including any fallthrough into original code.
    pub continuations: &'a [u16],
}

/// The facts shared by all arrivals at a program point.
#[derive(Debug)]
pub struct Proof {
    installed: Inventory<u16>,
    entry: u16,
    before: BTreeMap<u16, (Frame, Option<Instruction>)>,
    peak: u16,
}

impl Proof {
    /// Compare the original instruction bytes in input order with a snapshot.
    /// Use a separate mapping for each byte of the selected bank. File
    /// positions must be distinct. External calls and synthetic continuation
    /// markers are outside this check. Conditional returns retain their opcodes.
    pub fn check_output(
        &self,
        output: &[u8],
        offset: impl Fn(u16) -> Option<usize>,
    ) -> Result<(), crate::memory::OutputError<u16>> {
        self.installed
            .check(&mut crate::memory::image::output::Checker::new(
                output, offset,
            ))
    }

    /// State just before an instruction or at a declared continuation.
    /// At RET the return word is still present.
    pub fn before(&self, pc: u16) -> Option<&Frame> {
        self.before.get(&pc).map(|(frame, _)| frame)
    }

    /// Maximum additional bytes below entry SP, including the link pushed
    /// by CALL or RST. Private space inside the callee is excluded.
    pub fn peak_bytes(&self) -> u16 {
        self.peak
    }
}

/// Invalid inventory, interface or path.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A declaration is inconsistent with this body.
    #[error("invalid SM83 frame declaration: {0}")]
    Declaration(&'static str),
    /// The graph or one of its reachable instructions failed validation.
    #[error(transparent)]
    Path(#[from] PathError<::sm83::EncodeError, Violation>),
}

/// A frame requirement failed at an instruction.
#[derive(Debug, thiserror::Error)]
pub enum Violation {
    /// A frame, call or control requirement failed.
    #[error("SM83 at {0:#06x}: {1}")]
    Frame(u16, &'static str),
    /// A required byte was missing, repeated or had the wrong origin.
    #[error("SM83 at {0:#06x}: {1}")]
    Write(u16, writes::Error<u16, Origin>),
    /// The instruction cannot establish the origin of a required byte.
    #[error("SM83 at {0:#06x}: unsupported or unresolved write to {1:#06X}")]
    Unresolved(u16, u16),
    /// The selected arm did not supply the declared register origin.
    #[error("SM83 at {0:#06X}: arm {1:#06X} expected {2:?} from {3:?}")]
    Register(u16, u16, ::sm83::ByteRegister, Origin),
    /// HL changed by a different amount or its relationship was lost.
    #[error("SM83 at {0:#06X}: arm {1:#06X} expected HL change {2}, found {3:?}")]
    Cursor(u16, u16, i16, Option<i16>),
}

/// Check a routine and return its byte origins. Require every listed
/// instruction, call and continuation to be reachable. Check preservation
/// and the required outputs with [Proof::before] at each relevant point.
///
/// Only declared unconditional calls resume. A store outside the tracked
/// frame needs independent confirmation from `disjoint` that it cannot touch
/// any live stack byte. A lost pointer is never itself such evidence.
/// A conditional RET checks the taken arm here. Its fallthrough must
/// independently reach an exit. Indirect exits, conditional calls and
/// arbitrary SP writes fail closed.
pub fn verify(
    code: &[(u16, Instruction)],
    entry: u16,
    contract: &Contract<'_>,
    disjoint: impl Fn(u16, MemoryAddress) -> bool,
) -> Result<Proof, Error> {
    verify_with_writes(code, entry, contract, &[], disjoint)
}

/// Check [verify]'s frame rules and require exactly one direct store
/// from A to each declared byte on every path to a return or continuation.
///
/// Each pair names an address and its expected origin at the store.
/// Both absolute and immediate high-page stores use the full address.
/// Outputs must be disjoint from the stack. For every other store,
/// `disjoint` must justify separation from both the stack and all outputs.
/// Calls after an output are rejected because they can change that byte.
/// A loop that initializes its outputs anew on each iteration should
/// declare the next iteration as a continuation of the checked interval.
pub fn verify_with_writes(
    code: &[(u16, Instruction)],
    entry: u16,
    contract: &Contract<'_>,
    outputs: &[(u16, Origin)],
    disjoint: impl Fn(u16, MemoryAddress) -> bool,
) -> Result<Proof, Error> {
    check(code, entry, contract, outputs, &[], disjoint)
}

/// Require exactly one [WriteArm] on every path to an exit. The selected
/// obligations start before the arm's first instruction and survive joins.
/// A second selection or any call after selection fails. Before selection
/// all declared outputs are protected against stores. The caller must
/// establish the effects of earlier calls and the disjointness of every
/// other store from the frame and all outputs, as in [verify_with_writes].
/// Check which inputs choose each arm separately with [Proof::verify_byte_routes].
pub fn verify_with_write_arms(
    code: &[(u16, Instruction)],
    entry: u16,
    contract: &Contract<'_>,
    arms: &[WriteArm<'_>],
    disjoint: impl Fn(u16, MemoryAddress) -> bool,
) -> Result<Proof, Error> {
    if arms.is_empty() {
        return Err(Error::Declaration("missing output arms"));
    }
    arms::validate(arms, code)?;
    check(code, entry, contract, &[], arms, disjoint)
}

fn check(
    code: &[(u16, Instruction)],
    entry: u16,
    contract: &Contract<'_>,
    outputs: &[(u16, Origin)],
    arms: &[WriteArm<'_>],
    disjoint: impl Fn(u16, MemoryAddress) -> bool,
) -> Result<Proof, Error> {
    use Error::Declaration;
    let disjoint = |pc, addr| {
        !arms.iter().any(|a| {
            a.outputs
                .iter()
                .any(|&(k, _)| addr == MemoryAddress::Direct(k))
        }) && disjoint(pc, addr)
    };
    let writes =
        RequiredWrites::new(outputs).map_err(|_| Declaration("duplicate required output byte"))?;
    if contract.return_offset.is_some_and(|n| {
        n.checked_add(2)
            .is_none_or(|end| end > contract.stack_bytes)
    }) || contract.writable.iter().any(|&n| {
        n >= contract.stack_bytes || contract.return_offset.is_some_and(|r| n == r || n == r + 1)
    }) {
        return Err(Declaration("invalid entry frame or protected return"));
    }
    let mut spans = BTreeMap::new();
    let mut installed = Vec::with_capacity(code.len());
    for &(pc, op) in code {
        installed.push(Encoding::new::<Sm83>(pc, &op).map_err(Declaration)?);
        let end = pc
            .checked_add(op.encoded_len() as u16)
            .ok_or(Declaration("wrapping instruction"))?;
        if spans.insert(pc, end).is_some() {
            return Err(Declaration("duplicate instruction"));
        }
    }
    if !spans.contains_key(&entry) {
        return Err(Declaration("missing body entry"));
    }
    // RET cc has an unchanged one-byte fallthrough. Project that arm into
    // the closed graph and check the taken arm on the original op below.
    let mut inventory = code.to_vec();
    for (_, op) in &mut inventory {
        if matches!(op, Instruction::ReturnIf(_)) {
            *op = Instruction::Nop;
        }
    }
    // Zero-length stops close the graph. These terminal markers are
    // never decoded from the image or applied as a RET.
    for &pc in contract.continuations {
        if spans.insert(pc, pc).is_some() {
            return Err(Declaration("duplicate or internal continuation"));
        }
        inventory.push((pc, Instruction::Return));
    }
    if spans
        .keys()
        .skip(1)
        .zip(spans.values())
        .any(|(start, end)| start < end)
    {
        return Err(Declaration("overlapping instructions or continuation"));
    }
    let mut calls = BTreeMap::new();
    for call in contract.calls {
        if spans.get(&call.site).is_none_or(|&end| end <= call.site) {
            return Err(Declaration("call outside body"));
        }
        if calls.insert(call.site, call).is_some()
            || spans
                .range(..=call.target)
                .next_back()
                .is_some_and(|(&start, &end)| start == call.target || call.target < end)
        {
            return Err(Declaration("duplicate call or internal target"));
        }
    }
    // A weaker incoming state at a join replaces the previous observation.
    // Observations never feed back into the path transfer.
    let before = RefCell::new(BTreeMap::new());
    let peak = Cell::new(contract.stack_bytes);
    FlowGraph::<Sm83>::verify_paths_with_join(
        &inventory,
        entry,
        |_, _| false,
        arms::Paths::new(Frame::new(contract.stack_bytes), writes),
        arms::Paths::join,
        |step, paths| {
            let pc = *step.point;
            if let Some(arm) = arms.iter().find(|arm| arm.entry == pc) {
                paths.select(arm)?;
            }
            let instruction = code.get(step.index).map(|&(_, op)| op);
            let common = paths
                .common()
                .ok_or(Violation::Frame(pc, "incompatible arm frames"))?;
            before.borrow_mut().insert(pc, (common, instruction));
            if step.index >= code.len() {
                paths.complete(pc, arms)?;
                return Ok(PathAction::Exit);
            }
            let op = code[step.index].1;
            if matches!(op, Instruction::CallIf(..)) {
                return Err(Violation::Frame(pc, "conditional call"));
            }
            let call = calls.get(&pc);
            if let ControlAction::LinkedTransfer {
                target: ControlTarget::Direct(target),
                ..
            } = step.semantics.control_flow.action
            {
                let call = call
                    .filter(|c| c.target == target)
                    .ok_or(Violation::Frame(pc, "undeclared call or wrong target"))?;
                let state = paths.before_call(pc)?;
                if !state.writes.is_untouched() {
                    return Err(Violation::Frame(pc, "call after required write"));
                }
                peak.set(peak.get().max(state.frame.link_depth(pc)?));
                state.frame.resume(call, contract)?;
                return Ok(PathAction::ResumeCall);
            }
            if call.is_some() {
                return Err(Violation::Frame(pc, "missing declared call"));
            }
            match op {
                Instruction::Return | Instruction::ReturnIf(_) => {
                    for state in paths.states() {
                        state.frame.check_return(pc, contract)?;
                    }
                    paths.complete(pc, arms)?;
                    Ok(if op == Instruction::Return {
                        PathAction::Exit
                    } else {
                        PathAction::Continue
                    })
                }
                Instruction::JumpHl => Err(Violation::Frame(pc, "indirect exit")),
                _ => {
                    for state in paths.states() {
                        state.track_hl(op, step.semantics);
                        state.frame.step(
                            pc,
                            op,
                            step.semantics,
                            contract,
                            &mut state.writes,
                            &disjoint,
                        )?;
                        peak.set(peak.get().max(state.frame.depth()));
                    }
                    Ok(PathAction::Continue)
                }
            }
        },
    )?;
    Ok(Proof {
        installed: Inventory(Ok(installed)),
        entry,
        before: before.into_inner(),
        peak: peak.get() - contract.stack_bytes,
    })
}
