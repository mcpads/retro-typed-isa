//! Check an invariant without running the guarded worklist. Every directed
//! obligation is tested in the caller's fixed table before it can pass.
use super::{GuardedAnalysis, GuardedProfile};
use crate::{
    ByteSpan, MAX_ALTERNATIVES, RegisterAnalysis, choices,
    memory::{CertificateError, MemoryProfile, Policy, Violation},
};
use std::hash::Hash;
use typed_isa_core::{DirectControlKind, LocatedPoint};
mod values;

/// A product of register alternatives under one arrival key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedState {
    /// Assignment number, as in [GuardedAnalysis::flags_before], not a mask.
    pub flags: u8,
    /// A branch decision taken before a delay slot. Only slots may carry it.
    pub pending: Option<bool>,
    /// One cell per tracked register. None covers all words. A finite set
    /// is nonempty, strictly increasing and at most [MAX_ALTERNATIVES] long.
    /// A tracked flag must match the key as a singleton.
    pub values: Vec<Option<Vec<u32>>>,
}

/// Untrusted arrival information. No proposed edges, addresses or grants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedCertificate {
    /// One list per structural graph index, with unique (flags, pending) keys.
    pub states: Vec<Vec<GuardedState>>,
}

impl<S: MemoryProfile> GuardedAnalysis<'_, S> {
    /// Export the arrivals for [GuardedCertificate::check].
    pub fn certificate(&self) -> GuardedCertificate {
        GuardedCertificate {
            states: self
                .points
                .iter()
                .map(|point| {
                    point
                        .before
                        .iter()
                        .map(|a| GuardedState {
                            flags: a.key.flags,
                            pending: a.key.pending,
                            values: a
                                .values
                                .iter()
                                .map(|v| v.numbers().map(<[u32]>::to_vec))
                                .collect(),
                        })
                        .collect()
                })
                .collect(),
        }
    }
}

fn assignments(domain: u16) -> impl Iterator<Item = u8> {
    (0..16).filter(move |f| domain & (1u16 << f) != 0)
}

impl GuardedCertificate {
    /// Check every seed, local edge and executing operand against the
    /// original analysis and the given logical policy. The ordinary
    /// graph supplies structural points, instructions and entry inputs.
    /// Neither ordinary nor guarded register solutions supply conclusions.
    pub fn check<S: GuardedProfile>(
        &self,
        base: &RegisterAnalysis<S>,
        policy: &Policy<'_>,
    ) -> Result<(), CertificateError>
    where
        S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
        S::CodeLocation: Hash,
    {
        self.check_with(base, policy, |_, _, _| Ok(()))
    }

    pub(crate) fn check_with<S: GuardedProfile, E: From<Violation>>(
        &self,
        base: &RegisterAnalysis<S>,
        policy: &Policy<'_>,
        mut write: impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<(), CertificateError<E>>
    where
        S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
        S::CodeLocation: Hash,
    {
        use CertificateError::*;
        let graph = base.graph();
        let expected = graph.facts().instructions().len();
        if self.states.len() != expected {
            return Err(PointCount {
                expected,
                actual: self.states.len(),
            });
        }
        for (i, rows) in self.states.iter().enumerate() {
            for (state, row) in rows.iter().enumerate() {
                if !row.valid::<S>(&base.locations, graph.slot_owner(i).is_some())
                    || rows[..state]
                        .iter()
                        .any(|s| s.flags == row.flags && s.pending == row.pending)
                {
                    return Err(InvalidState {
                        input: graph.input_index(i).unwrap(),
                        state,
                    });
                }
            }
        }
        for flags in assignments(S::ENTRY) {
            let entry = self.states[0]
                .iter()
                .find(|s| s.flags == flags && s.pending.is_none())
                .ok_or(MissingEntry)?;
            for (j, l) in base.locations.iter().enumerate() {
                if let Some(offer) = &entry.values[j] {
                    let seed = S::flag_value(flags, l).or(base.entry[j]);
                    if !seed.is_some_and(|n| offer.binary_search(&n).is_ok()) {
                        return Err(MissingEntry);
                    }
                }
            }
        }
        for (i, rows) in self.states.iter().enumerate() {
            for (state, row) in rows.iter().enumerate() {
                let input = graph.input_index(i).unwrap();
                let execute = S::executes(&base.instructions[i], row.flags);
                if execute {
                    let resolve = |read: &dyn Fn(&S::Location) -> Option<u32>| {
                        S::operands_with(base, i, |l| {
                            S::flag_value(row.flags, l).or_else(|| read(l))
                        })
                    };
                    let all =
                        choices::cases(&base.locations, |j| row.values[j].as_deref(), resolve)
                            .unwrap_or_else(|| vec![resolve(&|l| row.single(&base.locations, l))]);
                    for case in all {
                        let operands = case.ok_or_else(|| E::from(Violation::Missing { input }))?;
                        policy.check_operands(input, &operands, &mut write)?;
                    }
                }
                self.edges(base, i, state, execute)?;
            }
        }
        Ok(())
    }

    fn edges<S: GuardedProfile, E>(
        &self,
        base: &RegisterAnalysis<S>,
        i: usize,
        state: usize,
        execute: bool,
    ) -> Result<(), CertificateError<E>>
    where
        S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
        S::CodeLocation: Hash,
    {
        let graph = base.graph();
        let items = graph.facts().instructions();
        let row = &self.states[i][state];
        let owner = graph.slot_owner(i);
        let flow = &items[owner.unwrap_or(i)].semantics.control_flow;
        let target = flow.action.direct_transfer();
        let conditional = owner.is_none()
            && flow.fallthrough.is_some()
            && matches!(target, Some((_, DirectControlKind::Transfer)));
        let ins = &base.instructions[i];
        let local = |read: &dyn Fn(&S::Location) -> Option<u32>| {
            if !execute {
                return (1 << row.flags, conditional.then_some(false));
            }
            let get = |l: &S::Location| S::flag_value(row.flags, l).or_else(|| read(l));
            let out = S::next_flags(ins, &items[i].point, &items[i].semantics, row.flags, get);
            let taken = if conditional {
                S::branch(ins, row.flags, get)
            } else {
                None
            };
            (out, taken)
        };
        let paths = choices::cases_with_bindings(
            &base.locations,
            |j| row.values[j].as_deref(),
            local,
            |out, b| (out, b),
        )
        .unwrap_or_else(|| vec![(local(&|l| row.single(&base.locations, l)), vec![])]);
        let input = graph.input_index(i).unwrap();
        for ((domain, branch), bindings) in paths {
            if domain == 0 || domain & !S::ENTRY != 0 {
                return Err(CertificateError::InvalidState { input, state });
            }
            for &dest in graph.successors(i).unwrap() {
                let slot = graph.slot_owner(dest) == Some(i);
                let pending = if slot { branch } else { None };
                if !slot && let Some(take) = row.pending.or(branch) {
                    let pc = items[dest].point.code_location();
                    let direct = target.is_some_and(|(p, _)| p.code_location() == pc);
                    let sequential = flow
                        .fallthrough
                        .as_ref()
                        .is_some_and(|p| p.code_location() == pc);
                    // A single address may play both roles after a slot.
                    if direct != sequential && take != direct {
                        continue;
                    }
                }
                for flags in assignments(domain) {
                    let accepted = self.states[dest].iter().any(|next| {
                        next.flags == flags
                            && next.pending == pending
                            && values::registers(base, i, row, execute, &bindings, next)
                    });
                    if !accepted {
                        return Err(CertificateError::MissingSuccessor {
                            input,
                            successor: graph.input_index(dest).unwrap(),
                        });
                    }
                }
            }
        }
        Ok(())
    }
}

impl GuardedState {
    fn single<L: Eq>(&self, locations: &[L], l: &L) -> Option<u32> {
        let i = locations.iter().position(|r| r == l)?;
        let [v] = self.values[i].as_deref()? else {
            return None;
        };
        Some(*v)
    }
    fn valid<S: GuardedProfile>(&self, locations: &[S::Location], slot: bool) -> bool {
        self.flags < 16
            && S::ENTRY & (1 << self.flags) != 0
            && (slot || self.pending.is_none())
            && self.values.len() == locations.len()
            && self.values.iter().zip(locations).all(|(cell, l)| {
                if let Some(bit) = S::flag_value(self.flags, l) {
                    return matches!(cell.as_deref(),Some([n]) if *n==bit);
                }
                cell.as_ref().is_none_or(|xs| {
                    !xs.is_empty() && xs.len() <= MAX_ALTERNATIVES && xs.is_sorted_by(|a, b| a < b)
                })
            })
    }
}
