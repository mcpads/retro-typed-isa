//! Recheck a supplied invariant over whole-instruction boundaries. The
//! checker does not read a producer's outgoing states or cached blocks.
use super::{Block, RepeatAnalysis, RepeatProfile};
use crate::{
    ByteSpan, MAX_ALTERNATIVES, RegisterAnalysis,
    alignment::Access,
    memory::{CertificateError, Policy, Reason, Violation},
};
use std::hash::Hash;
use typed_isa_core::{AccessKind, LocatedPoint};

/// One correlated assignment. An unknown value covers every possible word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeatState {
    /// In the original tracked-location order.
    pub values: Vec<Option<u32>>,
}

/// Arrival states only. The checker derives every memory operand and exit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeatCertificate {
    /// One list per graph index. Each list is a disjunction of assignments.
    pub states: Vec<Vec<RepeatState>>,
}

impl<S: RepeatProfile> RepeatAnalysis<S> {
    /// Export the proposed arrivals for [RepeatCertificate::check].
    pub fn certificate(&self) -> RepeatCertificate {
        RepeatCertificate {
            states: self
                .points
                .iter()
                .map(|p| {
                    p.before
                        .values
                        .iter()
                        .map(|v| RepeatState { values: v.clone() })
                        .collect()
                })
                .collect(),
        }
    }
}

pub(super) fn includes(row: &[Option<u32>], required: &[Option<u32>]) -> bool {
    row.len() == required.len()
        && row
            .iter()
            .zip(required)
            .all(|(offer, need)| offer.is_none() || offer == need)
}

impl RepeatCertificate {
    /// Check the independent entry, every internal successor and all
    /// possible data accesses. Use the same ordinary analysis, for example
    /// [RepeatAnalysis::ordinary]. This proves logical permissions within
    /// the supplied graph. No return or continuation is assumed.
    pub fn check<S: RepeatProfile>(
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

    pub(in crate::memory) fn check_with<S: RepeatProfile, E: From<Violation>>(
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
        let items = graph.facts().instructions();
        if self.states.len() != items.len() {
            return Err(PointCount {
                expected: items.len(),
                actual: self.states.len(),
            });
        }
        let covers =
            |i: usize, needed: &[_]| self.states[i].iter().any(|s| includes(&s.values, needed));
        let original = |i| graph.input_index(i).expect("structural point");
        for (i, rows) in self.states.iter().enumerate() {
            if let Some(state) = rows.iter().position(|row| {
                row.values.len() != base.locations.len()
                    || row
                        .values
                        .iter()
                        .zip(&base.locations)
                        .any(|(v, l)| v.is_some_and(|n| !S::fits_value(l, n)))
            }) {
                return Err(InvalidState {
                    input: original(i),
                    state,
                });
            }
        }
        if !covers(0, &base.entry) {
            return Err(MissingEntry);
        }
        for (i, rows) in self.states.iter().enumerate() {
            let input = original(i);
            let item = &items[i];
            let ins = &base.instructions[i];
            for state in rows {
                let read =
                    |l: &S::Location| state.values[base.locations.iter().position(|r| r == l)?];
                let block = S::block(ins, &item.point, read).map_err(|(kind, error)| {
                    E::from(Violation::Operand {
                        input,
                        operand: usize::from(kind == AccessKind::Write),
                        kind,
                        reason: Reason::Address(error),
                    })
                })?;
                let check_exit = |end: Option<super::Exit>| {
                    let mut needed = state.values.clone();
                    for (cell, l) in needed.iter_mut().zip(&base.locations) {
                        if item.semantics.may_write::<S>(l) {
                            *cell = if block.is_some() {
                                end.and_then(|e| S::project(e, l))
                            } else {
                                crate::written_constant::<S>(
                                    ins,
                                    &item.point,
                                    &item.semantics,
                                    l,
                                    read,
                                )
                            };
                        }
                    }
                    for &dest in graph.successors(i).expect("structural point") {
                        // The block covers this edge by construction. An
                        // ordinary instruction must justify its own backedge.
                        if (dest != i || block.is_none()) && !covers(dest, &needed) {
                            return Err(MissingSuccessor {
                                input,
                                successor: original(dest),
                            });
                        }
                    }
                    Ok(())
                };
                if let Some(plan) = block {
                    check_steps(plan, input, policy, &mut write)?;
                    let lengths = plan.lengths();
                    let count = *lengths.end() - *lengths.start() + 1;
                    if count > MAX_ALTERNATIVES as u32 {
                        // One obligation covering all values of every write.
                        check_exit(None)?;
                    } else {
                        for n in lengths {
                            check_exit(plan.exit(n))?;
                        }
                    }
                } else {
                    let ops = S::operands_with(base, i, read)
                        .ok_or_else(|| E::from(Violation::Missing { input }))?;
                    policy.check_operands(input, &ops, &mut write)?;
                    check_exit(None)?;
                }
            }
        }
        Ok(())
    }
}

// The sealed graph profiles have one read and optionally one write per
// iteration, with no temporary stack operations. Check directly from the
// indexed payload instead of replaying a cached list of transfer events.
pub(super) fn check_steps<E: From<Violation>>(
    plan: Block,
    input: usize,
    policy: &Policy<'_>,
    write: &mut impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
) -> Result<(), E> {
    use AccessKind::{Read, Write};
    let mut operand = 0;
    for i in 0..*plan.lengths().end() {
        let s = plan.step(i).expect("in range");
        for (kind, byte) in [(Read, Some(s.read)), (Write, s.write)] {
            let Some(address) = byte else { continue };
            let bytes = ByteSpan::new(address, 1).expect("single byte");
            policy
                .check(Access { kind, bytes })
                .map_err(|reason| Violation::Operand {
                    input,
                    operand,
                    kind,
                    reason,
                })?;
            if kind == Write {
                write(input, operand, bytes)?;
            }
            operand += 1;
        }
    }
    Ok(())
}

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(5)]
fn correlated_register_inclusion() {
    let required: [Option<u32>; 2] = kani::any();
    let proposal: [Option<u32>; 2] = kani::any();
    let permits = |row: [Option<u32>; 2], x: [u32; 2]| {
        row[0].is_none_or(|a| a == x[0]) && row[1].is_none_or(|b| b == x[1])
    };
    if includes(&proposal, &required) {
        let x = kani::any();
        assert!(!permits(required, x) || permits(proposal, x));
    } else {
        // Exhibit an excluded pair even for an unconstrained source.
        let value = |j: usize| required[j].unwrap_or(!proposal[j].unwrap_or(0));
        let witness = [value(0), value(1)];
        assert!(permits(required, witness) && !permits(proposal, witness));
    }
}
