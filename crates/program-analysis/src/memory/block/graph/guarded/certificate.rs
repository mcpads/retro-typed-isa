//! Check a fixed table of arrivals. Only the exporter reads the guarded
//! analysis. No proposed transitions, repeat lengths or access lists are used.
use super::{
    super::certificate::{check_steps, includes},
    Block, Exit, GuardedRepeatAnalysis, RepeatProfile,
};
use crate::{
    ByteSpan, MAX_ALTERNATIVES, RegisterAnalysis,
    memory::{CertificateError, Policy, Reason, Violation},
};
use std::hash::Hash;
use typed_isa_core::{AccessKind, DirectControlKind, LocatedPoint};

/// One correlated assignment at a whole-instruction boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedRepeatState {
    /// Assignment number, as in [GuardedRepeatAnalysis::flags_before].
    pub flags: u8,
    /// One cell per tracked location. None covers every word. A tracked
    /// control flag must be known and agree with the assignment.
    pub values: Vec<Option<u32>>,
}

/// Untrusted arrivals. Several rows with the same flags can retain
/// distinct register tuples, for example at different search stops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedRepeatCertificate {
    /// One disjunction per structural graph index.
    pub states: Vec<Vec<GuardedRepeatState>>,
}

impl<S: RepeatProfile> GuardedRepeatAnalysis<S> {
    /// Export the arrivals for [GuardedRepeatCertificate::check].
    pub fn certificate(&self) -> GuardedRepeatCertificate {
        GuardedRepeatCertificate {
            states: self
                .points
                .iter()
                .map(|point| {
                    point
                        .before
                        .iter()
                        .flat_map(|(&flags, rows)| {
                            rows.values.iter().map(move |values| GuardedRepeatState {
                                flags,
                                values: values.clone(),
                            })
                        })
                        .collect()
                })
                .collect(),
        }
    }
}

impl GuardedRepeatState {
    fn valid<S: RepeatProfile>(&self, locations: &[S::Location]) -> bool {
        self.flags < 16
            && S::ENTRY & (1 << self.flags) != 0
            && self.values.len() == locations.len()
            && self.values.iter().zip(locations).all(|(&value, l)| {
                value.is_none_or(|n| S::fits_value(l, n))
                    && S::flag_value(self.flags, l).is_none_or(|bit| value == Some(bit))
            })
    }
}

fn assignments(domain: u32) -> impl Iterator<Item = u8> {
    (0..16).filter(move |flags| domain & (1 << flags) != 0)
}

// Zilog UM008011-0816, pp. 48, 132–143, and WDC table 5-5. Derive
// membership from the legal stop length, independently of register
// projections. None stands for all lengths of a widened search.
fn permits_stop(plan: Block, length: Option<u32>, before: u8, after: u8) -> bool {
    match plan.end {
        Exit::W65c816 { .. } => before == after,
        // A search can have DE supplied despite having no destination.
        Exit::Z80 { .. } if plan.destination.is_some() => after == before & !1,
        Exit::Z80 { .. } => {
            let negative = after & 8 != 0;
            let equal = after & 4 != 0;
            let remaining = after & 1 != 0;
            // An early stop is necessarily a match. The final comparison
            // can be equal or have a nonzero result of either sign.
            (before ^ after) & 2 == 0
                && !(equal && negative)
                && (!remaining || equal)
                && length.is_none_or(|n| remaining == (n < plan.limit))
        }
        Exit::HuC6280 { .. } => unreachable!("not a repeat graph profile"),
    }
}

fn widened(plan: Block) -> bool {
    let lengths = plan.lengths();
    lengths.end() - lengths.start() >= MAX_ALTERNATIVES as u32
}

fn check_stops<E>(
    plan: Block,
    before: u8,
    mut require: impl FnMut(u32, Option<Exit>) -> Result<(), E>,
) -> Result<(), E> {
    let mut check = |length| {
        let domain = (0..16)
            .filter(|&flags| permits_stop(plan, length, before, flags))
            .fold(0, |mask, flags| mask | (1 << flags));
        let exit = length.map(|n| plan.exit(n).expect("legal stop"));
        require(domain, exit)
    };
    if widened(plan) {
        // Every non-flag write is unknown under each possible assignment.
        check(None)
    } else {
        plan.lengths().try_for_each(|n| check(Some(n)))
    }
}

impl GuardedRepeatCertificate {
    fn covers(&self, index: usize, flags: u8, required: &[Option<u32>]) -> bool {
        self.states[index]
            .iter()
            .any(|row| row.flags == flags && includes(&row.values, required))
    }

    /// Check every independent entry assignment, enabled internal edge
    /// and executing access against the original graph and logical policy.
    /// Extra rows must satisfy the same obligations as reachable arrivals.
    /// External continuations and stable code remain caller obligations.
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
        let original = |i| graph.input_index(i).expect("structural point");
        if self.states.len() != items.len() {
            return Err(PointCount {
                expected: items.len(),
                actual: self.states.len(),
            });
        }
        for (i, rows) in self.states.iter().enumerate() {
            if let Some(state) = rows.iter().position(|row| !row.valid::<S>(&base.locations)) {
                return Err(InvalidState {
                    input: original(i),
                    state,
                });
            }
        }
        for flags in assignments(S::ENTRY) {
            let seed: Vec<_> = base
                .locations
                .iter()
                .zip(&base.entry)
                .map(|(l, &v)| S::flag_value(flags, l).or(v))
                .collect();
            if !self.covers(0, flags, &seed) {
                return Err(MissingEntry);
            }
        }
        for (i, rows) in self.states.iter().enumerate() {
            let input = original(i);
            let item = &items[i];
            let ins = &base.instructions[i];
            let flow = &item.semantics.control_flow;
            for (state, row) in rows.iter().enumerate() {
                let read = |l: &S::Location| {
                    S::flag_value(row.flags, l)
                        .or_else(|| row.values[base.locations.iter().position(|r| r == l)?])
                };
                let execute = S::executes(ins, row.flags);
                let block = if execute {
                    S::block(ins, &item.point, read).map_err(|(kind, error)| {
                        E::from(Violation::Operand {
                            input,
                            operand: usize::from(kind == AccessKind::Write),
                            kind,
                            reason: Reason::Address(error),
                        })
                    })?
                } else {
                    None
                };
                let branch = match (block, flow.action.direct_transfer(), &flow.fallthrough) {
                    (None, Some((target, DirectControlKind::Transfer)), Some(fallthrough)) => {
                        let taken = if execute {
                            S::branch(ins, row.flags, read)
                        } else {
                            Some(false)
                        };
                        taken.map(|taken| (taken, target, fallthrough))
                    }
                    _ => None,
                };
                let require = |domain: u32, exit: Option<Exit>| {
                    if domain == 0 || domain & !S::ENTRY != 0 {
                        return Err(InvalidState { input, state });
                    }
                    for flags in assignments(domain) {
                        let mut needed = row.values.clone();
                        for (cell, l) in needed.iter_mut().zip(&base.locations) {
                            if let Some(bit) = S::flag_value(flags, l) {
                                *cell = Some(bit);
                            } else if execute && item.semantics.may_write::<S>(l) {
                                *cell = if block.is_some() {
                                    exit.and_then(|end| S::project(end, l))
                                } else {
                                    S::written(
                                        ins,
                                        &item.point,
                                        &item.semantics,
                                        row.flags,
                                        l,
                                        read,
                                    )
                                };
                            }
                        }
                        for &dest in graph.successors(i).expect("structural point") {
                            if block.is_some() && dest == i {
                                continue;
                            }
                            if let Some((taken, target, fallthrough)) = branch {
                                let pc = items[dest].point.code_location();
                                let direct = target.code_location() == pc;
                                let sequential = fallthrough.code_location() == pc;
                                // Shared destinations belong to both arms.
                                if direct != sequential && taken != direct {
                                    continue;
                                }
                            }
                            if !self.covers(dest, flags, &needed) {
                                return Err(MissingSuccessor {
                                    input,
                                    successor: original(dest),
                                });
                            }
                        }
                    }
                    Ok(())
                };
                if let Some(plan) = block {
                    check_steps(plan, input, policy, &mut write)?;
                    check_stops(plan, row.flags, require)?;
                } else if execute {
                    let ops = S::operands_with(base, i, read)
                        .ok_or_else(|| E::from(Violation::Missing { input }))?;
                    policy.check_operands(input, &ops, &mut write)?;
                    require(
                        S::next_flags(ins, &item.point, &item.semantics, row.flags, read),
                        None,
                    )?;
                } else {
                    require(1 << row.flags, None)?;
                }
            }
        }
        Ok(())
    }
}

// Compare the checker's relation with the residual 16-bit counter and
// the three possible classes of final subtraction (zero, positive, negative).
#[cfg(all(kani, feature = "z80-core"))]
#[kani::proof]
fn certificate_stop_coverage() {
    use crate::memory::block::Z80Entry;
    use z80::Instruction::{Cpir, Ldir};
    let before: u8 = kani::any();
    let after: u8 = kani::any();
    kani::assume(before < 16 && after < 16);
    let bc: u16 = kani::any();
    let limit = if bc == 0 { 65536 } else { u32::from(bc) };
    let copy: bool = kani::any();
    let n: u32 = kani::any();
    kani::assume(n > 0 && n <= limit && (!copy || n == limit));
    let plan = Block::z80(
        &if copy { Ldir } else { Cpir },
        Z80Entry {
            hl: 0,
            de: Some(1),
            bc,
        },
    )
    .unwrap();
    let left = bc.wrapping_sub(n as u16);
    let carry = before & 2;
    let equal = after == carry + 4 + u8::from(left != 0);
    let unequal = after == carry || after == carry + 8;
    let expected = if copy {
        after == before - before % 2
    } else {
        equal || left == 0 && unequal
    };
    assert_eq!(permits_stop(plan, Some(n), before, after), expected);
    assert_eq!(widened(plan), !copy && limit > 256);
    if widened(plan) {
        let all = permits_stop(plan, None, before, after);
        assert!(!expected || all);
        assert_eq!(all, unequal || after == carry + 4 || after == carry + 5);
    }
}
