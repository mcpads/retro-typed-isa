//! Validate a delayed transfer including a possibly unchanged slot.
use super::*;
use program_analysis::{Definition, RegisterAnalysis, Value};
use typed_isa_core::AccessOccurrence;

/// Local proof of the outbound edge. Does not authorize any image writes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DelayedCall {
    /// Address of the linked transfer itself, after any setup instructions.
    pub instruction: u32,
    /// Address of the observed instruction executed before entering the callee.
    pub slot: u32,
    /// Direct destination or value proven at the indirect transfer.
    pub target: u32,
    /// Value written to the architectural link register.
    pub return_site: u32,
}

/// Local proof of a jump preserving the link register through its slot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DelayedJump {
    /// Address of the jump, after any setup instructions.
    pub instruction: u32,
    /// Address of the instruction executed before reaching the destination.
    pub slot: u32,
    /// Destination captured by the jump before its slot executes.
    pub target: u32,
}

enum Edge {
    Call(DelayedCall),
    Jump(DelayedJump),
}

impl Edge {
    fn into_call(self) -> Result<DelayedCall, Error> {
        match self {
            Self::Call(call) => Ok(call),
            Self::Jump(_) => Err(Error::Link),
        }
    }
}

/// Check one straight-line prefix ending in a linked SH-2 or PSX transfer.
/// The complete, separate slot must match the supplied bytes. Refuse a
/// conditional link, an unresolved target, a delayed load, a nested transfer
/// or a slot overwriting the link. The caller certifies an independent entry,
/// complete incoming edges, memory effects, callee and return behavior.
/// No equivalence to the displaced program is implied.
pub fn check_delayed_call<S>(
    origin: u32,
    prefix_and_call: &[S::Instruction],
    slot: &S::Instruction,
    observed_slot: &[u8],
    target: u32,
) -> Result<DelayedCall, Error>
where
    S: CallProfile<AnalysisPoint = u32, CodeLocation = u32>,
{
    validate::<S>(origin, prefix_and_call, slot, observed_slot, target, |v| {
        v.constant
    })?
    .into_call()
}

/// Check an SH-2 MOV.L from the literal pool immediately followed by JSR
/// through its destination register. Supply the exact architectural pool
/// address and its four immutable bytes in big-endian order. The caller
/// excludes physical aliases and guarantees those bytes at execution time.
/// All other obligations are as in [check_delayed_call].
pub fn check_sh2_literal_call(
    origin: u32,
    pair: &[sh2::Instruction; 2],
    slot: &sh2::Instruction,
    observed_slot: &[u8],
    literal: (u32, [u8; 4]),
    target: u32,
) -> Result<DelayedCall, Error> {
    sh2_literal_edge(origin, pair, slot, observed_slot, literal, target)?.into_call()
}

/// Check an SH-2 MOV.L and JMP through the loaded register. PR must survive
/// both the jump and the observed slot. The slot can reuse the register
/// holding the destination. Pool and entry obligations match
/// [check_sh2_literal_call]. Validate a return jump as a separate edge.
pub fn check_sh2_literal_jump(
    origin: u32,
    pair: &[sh2::Instruction; 2],
    slot: &sh2::Instruction,
    observed_slot: &[u8],
    literal: (u32, [u8; 4]),
    target: u32,
) -> Result<DelayedJump, Error> {
    match sh2_literal_edge(origin, pair, slot, observed_slot, literal, target)? {
        Edge::Jump(jump) => Ok(jump),
        Edge::Call(_) => Err(Error::Link),
    }
}

fn sh2_literal_edge(
    origin: u32,
    pair: &[sh2::Instruction; 2],
    slot: &sh2::Instruction,
    observed_slot: &[u8],
    literal: (u32, [u8; 4]),
    target: u32,
) -> Result<Edge, Error> {
    use sh2::Instruction::{Jmp, Jsr, MovLPcRel};
    let [MovLPcRel { rn, .. }, Jsr { rm } | Jmp { rm }] = *pair else {
        return Err(Error::Link);
    };
    let (address, bytes) = literal;
    if rn != rm
        || pair[0].literal_pool_address(origin) != Some(address)
        || address < origin.checked_add(6).ok_or(Error::Placement)?
        || address
            .checked_add(3)
            .is_none_or(|last| (address..=last).contains(&target))
    {
        return Err(Error::Link);
    }
    validate::<sh2::Sh2>(origin, pair, slot, observed_slot, target, |v| {
        (v.definitions.len() == 1 && v.definitions.contains(&Definition::Write(0)))
            .then_some(u32::from_be_bytes(bytes))
    })
}

fn validate<S>(
    origin: u32,
    prefix_and_transfer: &[S::Instruction],
    slot: &S::Instruction,
    observed_slot: &[u8],
    target: u32,
    resolve: impl FnOnce(&Value) -> Option<u32>,
) -> Result<Edge, Error>
where
    S: CallProfile<AnalysisPoint = u32, CodeLocation = u32>,
{
    let link = S::link_register().ok_or(Error::Link)?;
    let index = prefix_and_transfer
        .len()
        .checked_sub(1)
        .ok_or(Error::Link)?;
    let mut block = prefix_and_transfer.to_vec();
    block.push(slot.clone());
    let program = S::assemble(&origin, &block).ok_or(Error::Placement)?;
    let spans = S::instructions(&program);
    if spans.len() != block.len() || spans[index + 1].bytes.as_slice() != observed_slot {
        return Err(Error::Boundary);
    }
    let slot_pc = spans[index + 1].location;
    let width = u32::try_from(observed_slot.len()).map_err(|_| Error::Placement)?;
    let end = slot_pc.checked_add(width).ok_or(Error::Placement)?;
    if !target.is_multiple_of(width) {
        return Err(Error::Placement);
    }
    let mut locations = Vec::new();
    let mut code = Vec::new();
    for (i, span) in spans.iter().enumerate() {
        let ins = &span.instruction;
        let f = S::semantics(ins, &span.location).map_err(|_| Error::Placement)?;
        if S::delayed(ins).is_some() || (i != index && !plain::<S>(&f)) {
            return Err(Error::Boundary);
        }
        for a in &f.location_accesses {
            if S::tracks(&a.location) && !locations.contains(&a.location) {
                locations.push(a.location.clone());
            }
        }
        code.push((span.location, ins.clone()));
    }
    let analysis =
        RegisterAnalysis::<S>::analyze(&code, origin, &locations).map_err(|_| Error::Boundary)?;
    let graph = analysis.graph();
    if graph.slot_owner(index + 1) != Some(index) || graph.input_index(index) != Some(index) {
        return Err(Error::Boundary);
    }
    let items = graph.facts().instructions();
    let transfer = &items[index].semantics;
    if items[index + 1].semantics.may_write::<S>(&link)
        || transfer.control_flow.fallthrough.is_some()
    {
        return Err(Error::Link);
    }
    let instruction = spans[index].location;
    let (to, edge) = match &transfer.control_flow.action {
        ControlAction::LinkedTransfer {
            target: to,
            return_site,
        } if *return_site == end
            && transfer.location_accesses.iter().any(|a| {
                a.kind == AccessKind::Write
                    && a.occurrence == AccessOccurrence::Always
                    && a.location == link
            }) =>
        {
            (
                to,
                Edge::Call(DelayedCall {
                    instruction,
                    slot: slot_pc,
                    target,
                    return_site: *return_site,
                }),
            )
        }
        ControlAction::Transfer { target: to } if !transfer.may_write::<S>(&link) => (
            to,
            Edge::Jump(DelayedJump {
                instruction,
                slot: slot_pc,
                target,
            }),
        ),
        _ => return Err(Error::Link),
    };
    let resolved = match to {
        ControlTarget::Direct(t) => *t,
        ControlTarget::Indirect(t) => {
            let r = S::register_target(t)
                .filter(|r| r != &link)
                .ok_or(Error::Link)?;
            analysis
                .before(index, &r)
                .and_then(resolve)
                .ok_or(Error::Link)?
        }
    };
    if resolved != target {
        return Err(Error::Link);
    }
    Ok(edge)
}
