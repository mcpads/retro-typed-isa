//! Forward-only Z80 byte partitions.
use crate::{RegisterValue, RegisterValues};
use ::z80::{
    ByteOperand as Op, ByteRegister as R, Flag as F, Instruction as I, Location as L, Register16,
    Z80,
};
use L::{ByteRegister as Reg, Flag};
use typed_isa_core::{AccessKind, ControlAction, ControlTarget, FlowGraph};

/// A structurally checked acyclic fragment. The full graph retains every
/// conditional edge. Individual input cases can select only proved edges.
#[doc = concat!("\n```rust\n", include_str!("../../examples/checked_z80_routes.rs"), "\n```")]
#[derive(Debug)]
pub struct Z80ByteRoutes {
    graph: FlowGraph<Z80>,
    code: Vec<(u16, I)>,
    discovery: Vec<usize>,
}

/// Failure to determine a byte route under the declared inputs.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Z80RouteError {
    /// Empty, wrapping, undecodable or unreachable code.
    #[error("invalid Z80 byte-route inventory at {0:#06x}")]
    Inventory(u16),
    /// Unsupported side effect or control transfer.
    #[error("unsupported Z80 byte-route instruction at {0:#06x}")]
    Instruction(u16),
    /// Interior target is not a later instruction start.
    #[error("invalid Z80 edge from {0:#06x} to {1:#06x}")]
    Edge(u16, u16),
    /// Duplicate location, unsupported register or flag greater than one.
    #[error("invalid Z80 input at index {0}")]
    Input(usize),
    /// A branch cannot be assigned to a unique successor.
    #[error("unresolved Z80 condition at {0:#06x}")]
    Condition(u16),
    /// Store value is unknown, HL was replaced or a store already occurred.
    #[error("unproved Z80 store through entry HL at {0:#06x}")]
    Store(u16),
}

/// Facts on the unique external edge established for one input partition.
#[derive(Debug)]
pub struct Z80RouteExit {
    /// Direct target or sequential continuation outside the fragment.
    pub destination: u16,
    /// Byte written through the unmodified entry HL, or None for no write.
    pub stored: Option<u8>,
    values: RegisterValues<L>,
    written: Vec<R>,
}

impl Z80RouteExit {
    /// Exact value for a primary byte if established.
    pub fn byte(&self, r: R) -> Option<u8> {
        Some(self.values.get(&Reg(r)).constant()? as u8)
    }
    /// Exact value for both halves of a pair if established.
    pub fn pair(&self, r: Register16) -> Option<u16> {
        crate::profiles::z80::pair(r, |l| self.values.get(l).constant())
    }
    /// A documented flag after the fragment if established.
    pub fn flag(&self, flag: F) -> Option<bool> {
        Some(self.values.get(&Flag(flag)).constant()? != 0)
    }
    /// Whether this primary byte was written. Any flag write counts as a write to F.
    pub fn written(&self, r: R) -> bool {
        self.written.contains(&r)
    }
}

fn admitted(i: I) -> bool {
    use I::*;
    match i {
        Nop | Jr(_) | Jp(_) | JrCond(..) | JpCond(..) | AluImm(..) | Scf => true,
        LdRImm(r, _) | IncR(r) | DecR(r) | AluR(_, r) | LdRR(_, r) | Rot(_, r) => {
            r.register().is_some()
        }
        LdRRImm(pair, _) | AddHLRR(pair) => pair != Register16::Sp,
        _ => false,
    }
}

fn inputs(bindings: &[(L, u8)]) -> Result<RegisterValues<L>, Z80RouteError> {
    let mut values = RegisterValues::new(
        [R::A, R::B, R::C, R::D, R::E, R::H, R::L]
            .into_iter()
            .map(Reg)
            .chain(
                [
                    F::Zero,
                    F::Carry,
                    F::Sign,
                    F::ParityOverflow,
                    F::HalfCarry,
                    F::Subtract,
                ]
                .into_iter()
                .map(Flag),
            )
            .map(|l| (l, RegisterValue::Unknown))
            .collect(),
    );
    for (i, &(l, n)) in bindings.iter().enumerate() {
        let Some((_, v @ RegisterValue::Unknown)) =
            values.entries.iter_mut().find(|(loc, _)| *loc == l)
        else {
            return Err(Z80RouteError::Input(i));
        };
        if matches!(l, Flag(_)) && n > 1 {
            return Err(Z80RouteError::Input(i));
        }
        *v = RegisterValue::Constant(n.into());
    }
    Ok(values)
}

impl Z80ByteRoutes {
    /// Check a contiguous canonical fragment with no unreachable instructions.
    /// Accept primary byte loads, immediate register pairs except SP, ALU,
    /// register shifts and rotates, ADD HL,rr, INC/DEC on bytes, SCF, NOP,
    /// JR and JP. Only a one-byte store through
    /// the incoming HL is admitted. Calls, returns, indirect transfers and
    /// internal backedges are outside this policy. The exclusive end must fit.
    pub fn from_bytes(origin: u16, bytes: &[u8]) -> Result<Self, Z80RouteError> {
        use Z80RouteError::*;
        let mut next = origin;
        let mut code = Vec::new();
        let ops = ::z80::verify_placed_program(bytes, origin).map_err(|_| Inventory(origin))?;
        for op in ops {
            if !admitted(op) {
                return Err(Instruction(next));
            }
            code.push((next, op));
            let length = ::z80::encode_bytes(&op).map_err(|_| Inventory(next))?.len();
            next = next.checked_add(length as u16).ok_or(Inventory(next))?;
        }
        let graph = FlowGraph::<Z80>::propagate(&code, origin).map_err(|_| Inventory(origin))?;
        let mut discovery = vec![None; code.len()];
        for (k, item) in graph.facts().instructions().iter().enumerate() {
            discovery[graph.input_index(k).ok_or(Inventory(origin))?] = Some(k);
            if let ControlAction::Transfer {
                target: ControlTarget::Direct(to),
            } = item.semantics.control_flow.action
                && (origin..next).contains(&to)
                && (to <= item.point || code.binary_search_by_key(&to, |x| x.0).is_err())
            {
                return Err(Edge(item.point, to));
            }
        }
        let discovery = discovery
            .into_iter()
            .enumerate()
            .map(|(i, d)| d.ok_or(Inventory(code[i].0)))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            graph,
            code,
            discovery,
        })
    }

    /// Establish the unique outgoing edge for an explicit set of byte and
    /// flag assumptions. Unspecified inputs are unknown. This is a single
    /// forward pass over the acyclic graph. No unresolved branch can choose
    /// a default arm. The caller checks destination, writes, live registers,
    /// non-aliasing and mapping for every input in its independent domain.
    pub fn prove(&self, bindings: &[(L, u8)]) -> Result<Z80RouteExit, Z80RouteError> {
        use Z80RouteError::*;
        let mut result = Z80RouteExit {
            destination: self.code[0].0,
            stored: None,
            values: inputs(bindings)?,
            written: Vec::new(),
        };
        for (&(pc, op), &index) in self.code.iter().zip(&self.discovery) {
            if result.destination != pc {
                continue;
            }
            let facts = &self.graph.facts().instructions()[index].semantics;
            if let I::LdRR(Op::IndirectHl, src) = op {
                if result.stored.is_some() || result.written(R::H) || result.written(R::L) {
                    return Err(Store(pc));
                }
                let value = src
                    .register()
                    .and_then(|r| result.byte(r))
                    .ok_or(Store(pc))?;
                result.stored = Some(value);
            }
            let take = match op {
                I::JrCond(c, _) | I::JpCond(c, _) => {
                    let (f, want) = c.flag_test();
                    let v = result
                        .values
                        .get(&Flag(f))
                        .constant()
                        .ok_or(Condition(pc))?;
                    v == u32::from(want)
                }
                I::Jr(_) | I::Jp(_) => true,
                _ => false,
            };
            let flow = &facts.control_flow;
            result.destination = if take {
                let ControlAction::Transfer {
                    target: ControlTarget::Direct(to),
                } = flow.action
                else {
                    return Err(Instruction(pc));
                };
                to
            } else {
                flow.fallthrough.ok_or(Instruction(pc))?
            };
            for access in &facts.location_accesses {
                if access.kind != AccessKind::Write {
                    continue;
                }
                let r = match access.location {
                    Reg(r) => r,
                    Flag(_) => R::F,
                    // Admitted instructions cannot transfer R to or from A.
                    // Fetch increments cannot affect the reported bytes.
                    L::Memory { .. } | L::Refresh => continue,
                    _ => return Err(Instruction(pc)),
                };
                if !result.written(r) {
                    result.written.push(r);
                }
            }
            result.values = result.values.transfer::<Z80>(&op, &pc, facts);
        }
        Ok(result)
    }
}
