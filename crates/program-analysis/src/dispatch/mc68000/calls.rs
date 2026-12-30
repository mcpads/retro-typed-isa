//! Close an indexed JMP over explicitly contracted local routines.
use super::{M68000TableError, M68000WordTable};
use crate::{ByteSpan, frames, memory::StorageWindow};
use m68000::{
    AddressRegister, AnalysisPoint, CodeLocation, EffectiveAddress as Ea, Instruction as I,
    Mc68000, PrivilegeMode, Register, RegisterMask, SemanticError,
};
use std::collections::HashMap;
use typed_isa_core::FlowGraph;

mod demand;
mod storage;
use demand::Demand;

/// One complete body. Call indices in the frame contract refer to this
/// body's original instruction slice, independently of discovery order.
#[derive(Debug, Clone, Copy)]
pub struct M68000Routine<'a> {
    /// Exact logical entry and active stack bank.
    pub entry: AnalysisPoint,
    /// Every reachable instruction of the routine, including continuations.
    pub code: &'a [(CodeLocation, I)],
    /// Local obligations and one declaration per direct BSR or JSR.
    pub contract: frames::Contract<'a, AnalysisPoint, Register>,
}

/// Entry assumptions shared by all admitted IDs. Storage coordinates
/// use the 24-bit bus. The architectural SP and table words retain all bits.
#[derive(Debug, Clone, Copy)]
pub struct M68000DispatchContract<'a> {
    /// Active A7 bank throughout the selector and all bodies.
    pub privilege: PrivilegeMode,
    /// Distinct D0–D7 or A0–A6 identities required on every normal return.
    /// The selector must leave them intact. Each root must guarantee them.
    pub preserves: &'a [Register],
    /// Architectural A7 pointing to the caller's four-byte RTS record.
    pub sp: u32,
    /// Allocation containing all used stack bytes including that record.
    pub area: ByteSpan,
    /// Other bus spans that the stack must never alias. For stack
    /// diagnostics the selector and table follow these spans in that order.
    pub protected: &'a [ByteSpan],
    /// Stable bus to storage map for code, table, stack and protected spans.
    pub windows: &'a [StorageWindow],
}

/// A selector, destination, frame or storage obligation could not be proved.
#[derive(Debug, thiserror::Error)]
pub enum M68000DispatchError {
    /// Invalid three-instruction lookup or table layout.
    #[error(transparent)]
    Lookup(#[from] M68000TableError),
    /// Missing privilege, wrong JMP register or noncontiguous selector.
    #[error("expected a contiguous MC68000 lookup and JMP (Am) in a known mode")]
    Selector,
    /// Require exactly one expected target and four bytes per ID.
    #[error("MC68000 dispatch table or expected row count does not match the layout")]
    Length,
    /// The supplied big-endian longword disagrees with the independent row.
    #[error("MC68000 ID {id} selects {actual:#010x}, expected {expected:#010x}")]
    Destination {
        /// Zero-based selector.
        id: u32,
        /// Full logical address in the table.
        actual: u32,
        /// Expected logical address.
        expected: u32,
    },
    /// A row does not name a declared entry with the right context.
    #[error("no MC68000 routine at {target:#010x} for ID {id}")]
    Target {
        /// Zero-based selector.
        id: u32,
        /// Full logical address from this row.
        target: u32,
    },
    /// Duplicate, invalid, clobbered or unguaranteed register.
    #[error("unproved MC68000 dispatch preservation of {0:?}")]
    Preserve(Register),
    /// One body failed the local frame and path checks.
    #[error("MC68000 dispatch routine {routine}: {source}")]
    Frame {
        /// Index in the supplied routine list.
        routine: usize,
        /// Local diagnostic using the body's original instruction indices.
        source: frames::Error<SemanticError>,
    },
    /// Unsatisfied call, cyclic call graph or overlapping bodies.
    #[error(transparent)]
    Calls(#[from] frames::CallError),
    /// No selector or reachable call names this body.
    #[error("detached MC68000 dispatch routine {0}")]
    Detached(usize),
    /// Could not reconstruct register demand for a selected body.
    #[error("invalid register flow at MC68000 dispatch routine {0}")]
    Flow(usize),
    /// Invalid stack placement or unproved separation of any fixed bytes.
    #[error("MC68000 dispatch storage for routine {routine}: {source}")]
    Stack {
        /// Index of the root whose reservation was checked.
        routine: usize,
        /// Physical mapping, alias or stack violation.
        source: frames::StackError,
    },
}

use M68000DispatchError as Error;

#[derive(Debug, Clone, Copy)]
struct Root {
    routine: usize,
    peak: u32,
    demand: Demand,
}

/// Closed local dispatch, indexed by the original low-word selector.
#[derive(Debug)]
pub struct M68000Dispatch {
    cases: Vec<u32>,
    rows: Vec<Root>,
    largest: frames::StackReservation,
}

impl M68000Dispatch {
    /// Logical destinations in ID order, including repeated rows.
    pub fn cases(&self) -> &[u32] {
        &self.cases
    }

    /// Original routine index selected by this ID, or None outside the table.
    pub fn routine(&self, id: u32) -> Option<usize> {
        Some(self.root(id)?.routine)
    }

    fn root(&self, id: u32) -> Option<&Root> {
        self.rows.get(usize::try_from(id).ok()?)
    }

    /// Maximum additional stack bytes, including nested call records and
    /// excluding the incoming RTS record. None for an unadmitted ID.
    pub fn peak(&self, id: u32) -> Option<u32> {
        Some(self.root(id)?.peak)
    }

    /// Bus reservation and architectural SP on return for this ID.
    pub fn reservation(&self, id: u32) -> Option<frames::StackReservation> {
        storage::reservation(self.largest, self.peak(id)?)
    }

    /// Registers that may be read before an unconditional full write,
    /// with no demand after the root returns. Includes the index and A7.
    pub fn inputs(&self, id: u32) -> Option<RegisterMask> {
        self.live_in(id, RegisterMask::EMPTY)
    }

    /// Conservative D0–D7 and A0–A7 demand at **selector entry** for one
    /// admitted ID. Follow all structural arms of its root. At a direct
    /// call every register is considered an input, even a preserved one.
    /// A partial write cannot kill a whole-register demand. The supplied
    /// mask describes uses after RTS. CCR and memory are outside this query.
    pub fn live_in(&self, id: u32, live_on_return: RegisterMask) -> Option<RegisterMask> {
        Some(self.root(id)?.demand.live_in(live_on_return))
    }
}

impl M68000WordTable {
    /// Extend [Self::verify] with an adjacent JMP through the loaded address
    /// register. Supply exactly four immutable big-endian bytes and one
    /// independently expected logical target per ID. The caller establishes
    /// that the incoming low word is below `entries`. No guard is inferred.
    ///
    /// Require a known stack bank and valid incoming RTS record. All bodies
    /// obey [frames::m68000::certify] and all calls close locally. Require
    /// distinct storage for selector, bodies, table and used stack bytes.
    /// The caller establishes installed bytes, stable mappings, permissions,
    /// isolation from external writes and normal instruction completion.
    /// A path to a return does not establish termination.
    #[doc = concat!("\n```rust\n", include_str!("../../../examples/checked_m68000_dispatch_calls.rs"), "\n```")]
    pub fn verify_calls(
        self,
        code: &[(CodeLocation, I)],
        bytes: &[u8],
        expected: &[u32],
        routines: &[M68000Routine<'_>],
        contract: &M68000DispatchContract<'_>,
    ) -> Result<M68000Dispatch, Error> {
        self.check_layout()?;
        let (words, rest) = bytes.as_chunks::<4>();
        if !rest.is_empty()
            || words.len() != expected.len()
            || expected.len() != self.entries as usize
        {
            return Err(Error::Length);
        }
        let selector = self.selector(code, contract)?;
        let cases = words
            .iter()
            .zip(expected)
            .enumerate()
            .map(|(i, (&word, &target))| {
                let actual = u32::from_be_bytes(word);
                if actual == target {
                    Ok(actual)
                } else {
                    Err(Error::Destination {
                        id: i as u32,
                        actual,
                        expected: target,
                    })
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        let bodies = routines
            .iter()
            .enumerate()
            .map(|(routine, body)| {
                frames::m68000::certify(body.code, body.entry, &body.contract)
                    .map_err(|source| Error::Frame { routine, source })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let bounds = frames::verify_calls(&bodies)?;
        // The frame checks established disjoint bodies and exact call
        // targets. Index only full analysis points, never bus aliases.
        let entries: HashMap<_, _> = routines
            .iter()
            .enumerate()
            .map(|(i, r)| (r.entry, i))
            .collect();
        let mut rows = Vec::with_capacity(cases.len());
        let mut roots = vec![None; routines.len()];
        let mut work = Vec::new();
        for (id, &target) in cases.iter().enumerate() {
            let at = AnalysisPoint::new(CodeLocation::new(target), contract.privilege);
            let &i = entries.get(&at).ok_or(Error::Target {
                id: id as u32,
                target,
            })?;
            if let Some(root) = roots[i] {
                rows.push(root);
                continue;
            }
            let root = &routines[i];
            for &r in contract.preserves {
                if !root.contract.preserves.contains(&r) {
                    return Err(Error::Preserve(r));
                }
            }
            let peak = bounds.peak(i).expect("certified body");
            let demand = demand::entry(selector, root).ok_or(Error::Flow(i))?;
            let evidence = Root {
                routine: i,
                peak,
                demand,
            };
            roots[i] = Some(evidence);
            rows.push(evidence);
            work.push(i);
        }
        let largest = storage::place(self, code, &bounds, &work, routines, contract)?;
        let mut reached = vec![false; routines.len()];
        while let Some(i) = work.pop() {
            if !std::mem::replace(&mut reached[i], true) {
                work.extend(
                    routines[i]
                        .contract
                        .calls
                        .iter()
                        .map(|c| entries[&c.target]),
                );
            }
        }
        if let Some(i) = reached.iter().position(|v| !v) {
            return Err(Error::Detached(i));
        }
        Ok(M68000Dispatch {
            cases,
            rows,
            largest,
        })
    }

    fn selector(
        self,
        code: &[(CodeLocation, I)],
        contract: &M68000DispatchContract<'_>,
    ) -> Result<Demand, Error> {
        let jump = I::Jump {
            target: Ea::AddressIndirect(self.destination),
        };
        if code.len() != 4 || code[3].1 != jump || contract.privilege == PrivilegeMode::Unknown {
            return Err(Error::Selector);
        }
        self.verify(&code[..3])?;
        let entry = AnalysisPoint::new(code[0].0, contract.privilege);
        let graph = FlowGraph::<Mc68000>::propagate(code, entry).map_err(|_| Error::Selector)?;
        if graph.input_index(3) != Some(3) {
            return Err(Error::Selector);
        }
        let mut required = RegisterMask::EMPTY;
        for &r in contract.preserves {
            let location = demand::whole(entry, r);
            if required.contains(r)
                || r == Register::Address(AddressRegister::A7)
                || graph
                    .facts()
                    .instructions()
                    .iter()
                    .any(|item| item.semantics.may_write::<Mc68000>(&location))
            {
                return Err(Error::Preserve(r));
            }
            required.insert(r);
        }
        Ok(demand::selector(&graph))
    }
}
