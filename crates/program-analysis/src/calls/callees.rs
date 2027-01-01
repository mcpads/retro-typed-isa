//! Reuse normal-return obligations without accepting a detached ABI.

use super::{
    Error, Function, Machine, Permit, Proof, RegionExit, RegisterValues, Store, graph,
    inventory::Inventory, ordinary, region,
};
use crate::ReadyError;
use std::cell::RefCell;
use typed_isa_core::PathError;

/// Profiles with a checked word-stack convention and a delayed call.
/// Sealed to the supported SH-2, SH-4, PSX R3000A and Allegrex profiles.
#[expect(private_bounds, reason = "the frame and transfer rules are internal")]
pub trait CallProfile: Machine {}
impl<S: Machine> CallProfile for S {}

/// A failed call obligation or a mismatch with the supplied output.
#[derive(Debug, thiserror::Error)]
pub enum InstalledRegionError<F, L> {
    /// The caller or the combined inventory failed verification.
    #[error(transparent)]
    Analysis(#[from] Error<F, L>),
    /// The typed program and immutable pool must match the image.
    #[error(transparent)]
    Output(#[from] crate::memory::OutputError),
}

type Installed<F, L> = Result<super::RegionProof<L>, InstalledRegionError<F, L>>;

/// A closed, reusable set of verified definitions. The type fixes the
/// CPU profile. The borrowed instructions and declarations cannot be
/// replaced by an address or an assumed interface.
///
/// The proof covers the specified code on normal completion. Use the
/// combined [Proof::check_output] and establish placement, physical
/// disjointness and entry conditions for every concrete use.
#[cfg_attr(feature = "sh2-core", doc = concat!(
    "\n# Two calls through an immutable word\n\n```rust\n",
    include_str!("../../examples/checked_region_inputs.rs"), "\n```"
))]
pub struct VerifiedCallees<'a, S: CallProfile> {
    functions: Vec<Function<'a, S::Instruction, S::Location>>,
    alignment: u32,
    graph: Proof,
    stores: Vec<Write<S::Location>>,
}

// Retain each obligation, even if the worklist visits a store again
// with different facts. A caller can extend the pool and change the
// store policy, so the original approval alone is insufficient.
struct Write<L> {
    pc: u32,
    location: L,
    before: RegisterValues<L>,
}

impl<'a, S: CallProfile> VerifiedCallees<'a, S> {
    /// Check every definition and all its concrete dependencies now.
    /// Require normal subroutine exits and a closed, acyclic graph.
    /// The store policy has the obligations of [Store]. No external
    /// bodies, detour exits or mutable word permissions are accepted.
    pub fn verify(
        functions: &[Function<'a, S::Instruction, S::Location>],
        alignment: u32,
        literals: &[(u32, [u8; 4])],
        allow: impl Fn(Store<'_, S::Location>) -> bool,
    ) -> Result<Self, Error<S::SemanticError, S::Location>> {
        region::closed(functions)?;
        let stores = RefCell::new(Vec::new());
        let checked = super::verify::<S>(functions, alignment, literals, None, |store| {
            stores.borrow_mut().push(Write {
                pc: store.pc,
                location: *store.location,
                before: store.before.clone(),
            });
            ordinary(allow(store))
        })?;
        checked.graph.check_code_stores()?;
        Ok(Self {
            functions: functions.to_vec(),
            alignment,
            graph: checked.graph,
            stores: stores.into_inner(),
        })
    }

    /// The original definitions, dependencies and literal pool.
    pub fn graph(&self) -> &Proof {
        &self.graph
    }

    /// Verify a new, disjoint caller using the same profile, alignment
    /// and immutable words. Supply only additional literals. Recheck
    /// all non-stack stores, including those in the imported definitions,
    /// under this use's [Store] policy. Known store spans must avoid
    /// the combined code. Unresolved addresses and physical mirrors
    /// still require independent evidence.
    ///
    /// Supply register-indirect destinations with [Function::with_indirect_calls].
    /// The caller may declare entry requirements and incoming stack space.
    /// At [RegionExit::Call], it may still have live stack bytes and cannot
    /// promise any return values, saves or preservation. Its return site
    /// is outside this proof. At [RegionExit::Fallthrough], SP must be
    /// balanced and any declared outputs must hold at the continuation.
    pub fn verify_region(
        &self,
        mut caller: Function<'_, S::Instruction, S::Location>,
        exit: RegionExit<u32>,
        additional_literals: &[(u32, [u8; 4])],
        allow: impl Fn(Store<'_, S::Location>) -> bool,
    ) -> region::Checked<S::SemanticError, S::Location> {
        let contract = &caller.contract;
        if matches!(exit, RegionExit::Call { .. })
            && (!contract.preserves.is_empty()
                || !contract.saves.is_empty()
                || !contract.returns.is_empty())
        {
            return Err(Error::Contract(caller.entry));
        }
        caller.region_exit = Some(exit);
        let mut literals = additional_literals.to_vec();
        literals.extend(
            self.graph
                .literals
                .iter()
                .map(|(&address, &word)| (address, word)),
        );
        let proof = region::check::<S>(caller, &[], Some(self), self.alignment, &literals, allow)?;
        proof.graph.check_code_stores()?;
        Ok(proof)
    }

    /// As [Self::verify_region], returning observations only when
    /// [Proof::check_output] succeeds for the combined inventory.
    /// Supply a stable snapshot and a distinct file position for
    /// every byte, including all slots and unused definitions.
    pub fn verify_installed_region(
        &self,
        caller: Function<'_, S::Instruction, S::Location>,
        exit: RegionExit<u32>,
        additional_literals: &[(u32, [u8; 4])],
        allow: impl Fn(Store<'_, S::Location>) -> bool,
        output: &[u8],
        offset: impl Fn(u32) -> Option<usize>,
    ) -> Installed<S::SemanticError, S::Location> {
        let proof = self.verify_region(caller, exit, additional_literals, allow)?;
        proof.graph.check_output(output, offset)?;
        Ok(proof)
    }

    pub(super) fn definitions(&self) -> &[Function<'a, S::Instruction, S::Location>] {
        &self.functions
    }

    pub(super) fn include(
        &self,
        inventory: &Inventory<'_, S, impl Fn(Store<'_, S::Location>) -> Permit>,
        graph: &mut graph::Graph,
    ) -> Result<(), Error<S::SemanticError, S::Location>> {
        for write in &self.stores {
            let site = &inventory.sites[&write.pc];
            let store = Store {
                pc: write.pc,
                entry: site.entry,
                location: &write.location,
                before: &write.before,
            };
            let span = S::span(store.location, store.before);
            // No mutable words in a closed scope. Only the disjoint
            // grant can succeed, independent of the source register.
            inventory
                .policy
                .admit::<S>(store, span, false, None)
                .map_err(|e| Error::Path {
                    entry: site.entry,
                    source: PathError::Rejected(site.index, ReadyError::Policy(e)),
                })?;
        }
        for f in &self.functions {
            let mut local = graph::Local::default();
            local.observe(
                self.graph
                    .stack(f.entry)
                    .expect("verified definition")
                    .local(),
            );
            for &edge in self.graph.calls(f.entry).expect("verified definition") {
                local.call(edge);
            }
            graph.add(f.entry, local);
        }
        Ok(())
    }
}
