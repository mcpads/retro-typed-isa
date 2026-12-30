//! Link the validated prefix and each possible post-slot assignment to
//! a verified call tree. Calls keep their own return sites for safety.
//! Only the demand graph takes the union of a callee's return edges.

use super::{
    BTreeMap, ByteSpan, Cpu, FlowGraph, Gpr, I, Node, Policy, PsxPathContract, PsxPathError,
    PsxPaths, PsxTable, R, RegisterProfile,
};
use crate::{
    calls::arms::close,
    dispatch::{Arm, ArmContract, ArmError, VerifiedArms},
};
use psx_r3000a::{Location as L, SemanticError};
use typed_isa_core::PathAction;

/// A prefix, placement, argument, function or recovery obligation failed.
#[derive(Debug, thiserror::Error)]
pub enum PsxCallError {
    /// Invalid dispatch, inventory, entry or path.
    #[error(transparent)]
    Path(#[from] PsxPathError),
    /// The declared targets and their callees failed a contract.
    #[error(transparent)]
    Arms(#[from] ArmError<SemanticError, L>),
}

/// An immutable table and its closed set of returning routines.
#[derive(Debug)]
pub struct PsxCalls {
    paths: PsxPaths,
    arms: VerifiedArms,
}

impl PsxCalls {
    /// Structural successors and visible GPR demand. A call slot leads
    /// to the callee. A return slot leads to every verified continuation
    /// for that function. A root can also return to the caller.
    pub fn paths(&self) -> &PsxPaths {
        &self.paths
    }

    /// Actual call sites, roots and stack peak. Each caller uses its own
    /// continuation and callee contract, even when several sites share code.
    pub fn arms(&self) -> &VerifiedArms {
        &self.arms
    }
}

impl PsxTable<'_> {
    /// Check each row and the fallback as an entry into a closed set of
    /// functions. Each declared requirement must hold after the dispatch
    /// slot on **every** route to that entry. Supply distinct constant GPR
    /// inputs other than zero, SP, RA and the selector. SP comes from the
    /// placement. Enter without a pending load. Preserved GPRs cannot be
    /// written in the prefix and must be recovered by all roots.
    ///
    /// The given mapping must cover the entire code and table, protections
    /// and actual writes and frames. The prefix uses the data policy, even
    /// for a guard-slot SW. Body stack accesses use the call contracts and
    /// reservation. Non-stack stores need the data policy and separation.
    /// Non-stack body reads, indirect calls and open targets are unsupported.
    /// Assumes installed stable bytes, no asynchronous interference and
    /// normal completion. A structural return path does not prove termination.
    #[doc = concat!("\n# Dispatch to a non-leaf arm\n\n```rust\n",
        include_str!("../../../examples/checked_psx_dispatch_calls.rs"), "\n```")]
    pub fn verify_calls(
        &self,
        entry: &[(R, u32)],
        arms: &[Arm<'_, I, L>],
        contract: &ArmContract<'_, L>,
    ) -> Result<PsxCalls, PsxCallError> {
        let mut initial = vec![(R::SP, contract.placement.sp)];
        for &(reg, value) in entry {
            if matches!(reg, R::SP | R::RA) {
                return Err(PsxPathError::Input(reg).into());
            }
            initial.push((reg, value));
        }
        let mut preserves = Vec::new();
        for &l in contract.preserves {
            let Gpr(reg) = l else {
                return Err(ArmError::Invalid(l).into());
            };
            preserves.push(reg);
        }
        let mut protected = contract.placement.protected.to_vec();
        protected.extend_from_slice(contract.memory.protected);
        let policy = PsxPathContract {
            entry: &initial,
            preserves: &preserves,
            returns: &[],
            memory: Policy {
                protected: &protected,
                ..contract.memory
            },
            windows: Some(contract.placement.windows),
        };
        let code = self
            .code
            .iter()
            .chain(arms.iter().flat_map(|arm| arm.code))
            .cloned()
            .collect::<Vec<_>>();
        let (paths, verified) = self.with_prefix(
            &code,
            &policy,
            |paths, prefix, _| -> Result<_, PsxCallError> {
                if paths.dispatch.selector() == R::RA {
                    return Err(PsxPathError::Input(R::RA).into());
                }
                let mut routes = Vec::with_capacity(self.expected.len() + 1);
                for row in (0..self.expected.len()).map(Some).chain([None]) {
                    let target = row.map_or(self.fallback, |n| self.expected[n]);
                    let registers = prefix.registers(self.code, row, target)?;
                    let inputs = registers
                        .iter()
                        .enumerate()
                        .skip(1)
                        .filter_map(|(i, n)| n.map(|n| (Gpr(R::new(i as u8).unwrap()), n)))
                        .collect();
                    routes.push((target, inputs));
                }
                // verify_psx already checked both extents without wrap.
                let fixed = [
                    ByteSpan::new(self.code[0].0, self.code.len() as u32 * 4).unwrap(),
                    ByteSpan::new(self.base, self.bytes.len() as u32).unwrap(),
                ];
                let result = close::<Cpu>(arms, contract, &routes, &fixed)?;
                paths.link(arms, &result)?;
                Ok(result)
            },
        )?;
        Ok(PsxCalls {
            paths,
            arms: verified,
        })
    }
}

impl PsxPaths {
    fn link(&mut self, arms: &[Arm<'_, I, L>], checked: &VerifiedArms) -> Result<(), PsxPathError> {
        use PsxPathError::Exit;
        let nodes = std::cell::RefCell::new(&mut self.nodes);
        let mut resume = BTreeMap::<u32, Vec<u32>>::new();
        for arm in arms {
            for call in checked.proof().calls(arm.entry).ok_or(Exit(arm.entry))? {
                resume
                    .entry(call.target)
                    .or_default()
                    .push(call.site.wrapping_add(8));
            }
        }
        for arm in arms {
            let code = arm.code;
            let root = checked.roots().binary_search(&arm.entry).is_ok();
            let calls = checked.proof().calls(arm.entry).ok_or(Exit(arm.entry))?;
            // Use the path visitor's structural edges (including local call
            // continuations). Replace a summary edge only *after* its slot.
            FlowGraph::<Cpu>::verify_paths(code, arm.entry, Cpu::slot, (), |step, _| {
                let pc = *step.point;
                let mut next: Vec<_> = step.successors.iter().map(|&i| code[i].0).collect();
                let owner = step.slot_owner.map(|j| code[j].0);
                let mut returns = false;
                let action = match step.slot_owner.map(|i| &code[i]) {
                    Some((site, I::Jal { target })) => {
                        if next != [site.wrapping_add(8)]
                            || !calls.iter().any(|c| c.site == *site && c.target == *target)
                        {
                            return Err(Exit(pc));
                        }
                        next[0] = *target;
                        PathAction::ResumeCall
                    }
                    Some((_, I::Jr { rs: R::RA })) => {
                        if !next.is_empty() {
                            return Err(Exit(pc));
                        }
                        returns = root;
                        if let Some(cont) = resume.get(&arm.entry) {
                            next.extend_from_slice(cont);
                        }
                        if !root && next.is_empty() {
                            return Err(Exit(pc));
                        }
                        PathAction::Exit
                    }
                    _ => PathAction::Continue,
                };
                let mut node = Node::from_facts(pc, owner, next, step.semantics, |_| false)?;
                node.returns = returns;
                node.sort();
                nodes.borrow_mut().insert(pc, node);
                Ok(action)
            })
            .map_err(|_| Exit(arm.entry))?;
        }
        Ok(())
    }
}
