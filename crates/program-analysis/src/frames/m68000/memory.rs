//! Absolute data transfers under a concrete stack placement. No register
//! value or memory contents are assumed for an external load.
use super::{
    A7, Address, AnalysisPoint, ByteSpan, CodeLocation, Contract, Data, Ea, Effect, Error, I,
    Machine, Mc68000, PathStep, Proof, R, SemanticError,
};
use crate::{
    alignment::{
        self, Access,
        mc68000::{bus_span, scalar},
    },
    frames::{StackConvention, StackError, StackReservation, StackTarget, inspect},
    memory::{Policy, Reason, StorageWindow},
};
use std::cell::OnceCell;
use typed_isa_core::AccessKind;

/// Entry assumptions for [verify_leaf_with_memory]. All ranges and
/// windows use 24-bit bus addresses. Only `sp` is the full A7 value.
#[derive(Debug, Clone, Copy)]
pub struct MemoryPlacement<'a> {
    /// Entry A7 in the bank selected by the analysis point.
    pub sp: u32,
    /// Stack allocation including the incoming four-byte RTS record.
    pub area: ByteSpan,
    /// Permissions for absolute data operands. Protected bytes and their
    /// mirrors must also be disjoint from the actual stack reservation.
    pub policy: Policy<'a>,
    /// Stable storage identities for code, reserved stack, protected
    /// ranges and every byte of each data transfer.
    pub windows: &'a [StorageWindow],
}

/// Checked frame and the external operands in original input order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryProof {
    /// Local depth, normal exits and an empty list of calls.
    pub frame: Proof,
    /// Private bytes, incoming record and returned A7.
    pub stack: StackReservation,
    /// One (input index, bus access) for each absolute data instruction.
    /// Multiple paths to the same instruction share one entry.
    pub accesses: Vec<(usize, Access)>,
}

/// A failed leaf, placement or access obligation.
#[derive(Debug, thiserror::Error)]
pub enum MemoryError {
    /// A local peak cannot bound the private stack of an external callee.
    #[error("external calls require a separate stack and memory contract")]
    Calls,
    /// The underlying frame contract failed.
    #[error(transparent)]
    Frame(#[from] Error<SemanticError>),
    /// Code, stack and protected ranges could not be placed together.
    #[error(transparent)]
    Stack(#[from] StackError),
    /// Addressing, alignment or permissions failed at this input.
    #[error("data access at input {0}: {1}")]
    Access(usize, Reason),
    /// Input index and the first data byte missing from the map.
    #[error("input {0} has no mapping for data byte {1:#010x}")]
    Unmapped(usize, u32),
    /// Even an authorized access must respect physical separation.
    #[error("input {input} accesses {address:#010x}, alias of {target:?} at {other:#010x}")]
    Alias {
        /// Instruction index in the supplied code.
        input: usize,
        /// Accessed bus byte.
        address: u32,
        /// Conflicting bus byte.
        other: u32,
        /// Owner of the conflicting byte.
        target: StackTarget,
    },
}

enum Transfer {
    Load(R),
    Store,
}

fn absolute(op: I) -> Option<Transfer> {
    use Ea::{AbsoluteLong, AbsoluteWord};
    match op {
        I::Move {
            source: AbsoluteWord(_) | AbsoluteLong(_),
            destination: Ea::DataRegister(r),
            ..
        } => Some(Transfer::Load(Data(r))),
        I::MoveAddress {
            source: AbsoluteWord(_) | AbsoluteLong(_),
            destination: r,
            ..
        } if r != A7 => Some(Transfer::Load(Address(r))),
        I::Move {
            source: Ea::Immediate(_) | Ea::DataRegister(_) | Ea::AddressRegister(_),
            destination: AbsoluteWord(_) | AbsoluteLong(_),
            ..
        } => Some(Transfer::Store),
        _ => None,
    }
}

fn bus_access(step: &PathStep<'_, Mc68000>, op: &Transfer) -> Result<Access, alignment::Error> {
    let mut operands = step
        .semantics
        .location_accesses
        .iter()
        .filter_map(|access| scalar(*step.point, access, |_| None));
    let access = operands.next().ok_or(alignment::Error::NoMemory)??;
    let kind = match op {
        Transfer::Load(_) => AccessKind::Read,
        Transfer::Store => AccessKind::Write,
    };
    if access.kind != kind || operands.next().is_some() {
        return Err(alignment::Error::Unsupported);
    }
    let bytes = bus_span(access.bytes).ok_or(alignment::Error::Overflow)?;
    Ok(Access { kind, bytes })
}

/// Check a call-free body with the same entry and return obligations
/// as [super::verify]. Also admit MOVE or MOVEA between an absolute
/// address and a register, or an immediate store to an absolute address.
/// A7 cannot be a load destination. Every data read loses the destination
/// identity. No data access may overlap the code or reserved stack, even
/// through mirrors. Writes must also miss every protected alias.
///
/// The caller establishes the mapping, stack permissions, valid RTS
/// record and absence of interfering device effects throughout the body.
/// This check establishes neither transferred values nor device behavior.
pub fn verify_leaf_with_memory(
    code: &[(CodeLocation, I)],
    entry: AnalysisPoint,
    contract: &Contract<'_, AnalysisPoint, R>,
    placement: &MemoryPlacement<'_>,
) -> Result<MemoryProof, MemoryError> {
    if !contract.calls.is_empty() {
        return Err(MemoryError::Calls);
    }
    let operands = vec![OnceCell::new(); code.len()];
    let checked = inspect::<Mc68000>(code, entry, contract, None, |at, kind, step, state| {
        let Some(op) = absolute(*step.instruction) else {
            return Mc68000::effect(at, kind, step, state);
        };
        if step.point.privilege != at.privilege {
            return Err(super::Violation::Unsupported);
        }
        // The effective address is independent of incoming values.
        // Revisited paths must still apply the register transfer.
        let _ = operands[step.index].get_or_init(|| bus_access(step, &op));
        if let Transfer::Load(r) = op {
            state.set(r, None);
        }
        Ok(Effect::Ordinary)
    })?;
    let protected = placement.policy.protected;
    let stack = StackConvention::MC68000.reserve(
        placement.sp,
        checked.proof.peak,
        contract.alignment,
        placement.area,
        protected,
    )?;
    let index = stack.check_storage(placement.windows, &checked.spans, protected)?;
    let mut accesses = Vec::new();
    for (input, operand) in operands.into_iter().enumerate() {
        let Some(access) = operand.into_inner() else {
            continue;
        };
        let access = access.map_err(|e| MemoryError::Access(input, Reason::Address(e)))?;
        placement
            .policy
            .check(access)
            .map_err(|e| MemoryError::Access(input, e))?;
        if let Some((address, other, target)) = index
            .data_conflict(access.bytes, access.kind == AccessKind::Write)
            .map_err(|at| MemoryError::Unmapped(input, at))?
        {
            return Err(MemoryError::Alias {
                input,
                address,
                other,
                target,
            });
        }
        accesses.push((input, access));
    }
    Ok(MemoryProof {
        frame: checked.proof,
        stack,
        accesses,
    })
}
