//! Check an untrusted disjunction at each whole-instruction boundary.
//! Share the local plan, exit, scalar and branch expressions with the
//! producer. Never run its worklist or consult its cached plans or edges.
use super::{
    ByteSpan, Direction, L, MAX_ALTERNATIVES, Policy, Reason, RegisterAnalysis, Repeat, Row,
    Status, StringAnalysis, StringProfile, Transfer, Violation, is_repeat, plan, transfer::project,
};
use crate::memory::{CertificateError, strings::Flags};
use typed_isa_core::AccessKind;
use v30::Flag;

/// A correlated assignment at one graph point. Each absent bit or register
/// value admits every value of that component. DF is always concrete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringState {
    /// Direction on arrival, including any earlier DF changes.
    pub direction: Direction,
    /// ZF on arrival.
    pub zero: Option<bool>,
    /// CF on arrival.
    pub carry: Option<bool>,
    /// Cells in tracked-location order. Tracked DF, ZF and CF must match
    /// their fields above, including unknowns.
    pub values: Vec<Option<u32>>,
}

/// Proposed arrivals at whole-instruction boundaries. No path, count,
/// memory operand or exit supplied by the producer is trusted.
///
/// Each required arrival must fit a single proposed row. A required
/// unknown needs an unknown in that row. Every extra row has the same
/// memory and successor obligations, even at an unreachable point.
/// Comparisons with more than [MAX_ALTERNATIVES] possible lengths require
/// unknowns for modified registers and retain the three final orderings.
/// All candidate accesses are checked even then.
#[doc = concat!("\n# Checking a hand-written proposal\n\n```rust\n",
    include_str!("../../../../examples/checked_v30_string_certificate.rs"), "\n```")]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StringCertificate {
    /// One list per structural graph index, in graph order. An empty list
    /// claims the point cannot be reached. Order within a list is immaterial.
    pub states: Vec<Vec<StringState>>,
}

impl<S: StringProfile> StringAnalysis<S> {
    /// Export arrivals for [StringCertificate::check].
    pub fn certificate(&self) -> StringCertificate {
        StringCertificate {
            states: self
                .points
                .iter()
                .map(|point| {
                    point
                        .before
                        .iter()
                        .flat_map(|(status, rows)| {
                            rows.values.iter().map(move |values| StringState {
                                direction: status.dir,
                                zero: status.zero,
                                carry: status.carry,
                                values: values.clone(),
                            })
                        })
                        .collect()
                })
                .collect(),
        }
    }
}

impl StringState {
    fn status(&self) -> Status {
        Status {
            dir: self.direction,
            zero: self.zero,
            carry: self.carry,
        }
    }

    fn valid(&self, locations: &[L]) -> bool {
        self.values.len() == locations.len()
            && locations.iter().zip(&self.values).all(|(l, &v)| match l {
                L::Flag(Flag::Direction | Flag::Zero | Flag::Carry) => v == self.status().flag(l),
                L::Flag(_) => v.is_none_or(|n| n <= 1),
                L::Register8(_) => v.is_none_or(|n| n <= 0xff),
                L::Register16(_) | L::SegmentRegister(_) | L::Flags => {
                    v.is_none_or(|n| n <= 0xffff)
                }
                _ => false,
            })
    }
}

// Each obligation must fit one row, including its direction and flag pair.
// Combining projections from several rows would allow a swapped index,
// count or comparison result to justify an unrelated address.
fn includes(offer: Status, row: &[Option<u32>], need: Status, required: &[Option<u32>]) -> bool {
    offer.dir == need.dir
        && (offer.zero.is_none() || offer.zero == need.zero)
        && (offer.carry.is_none() || offer.carry == need.carry)
        && row.len() == required.len()
        && row.iter().zip(required).all(|(a, b)| a.is_none() || a == b)
}

impl StringCertificate {
    fn covers(&self, index: usize, status: Status, needed: &[Option<u32>]) -> bool {
        self.states[index]
            .iter()
            .any(|s| includes(s.status(), &s.values, status, needed))
    }

    /// Check the original entry, every possible internal edge and all
    /// memory permissions. Supply the independent initial DF, or None to
    /// require both directions. The ordinary graph, for example
    /// [StringAnalysis::ordinary], supplies placement, code and inputs.
    /// As in [RegisterAnalysis::with_strings], interruptions and opaque
    /// continuations are outside this contract.
    pub fn check<S: StringProfile>(
        &self,
        base: &RegisterAnalysis<S>,
        direction: Option<Direction>,
        policy: &Policy<'_>,
    ) -> Result<(), CertificateError> {
        self.check_with(base, direction, policy, |_, _, _| Ok(()))
    }

    pub(in crate::memory) fn check_with<S: StringProfile, E: From<Violation>>(
        &self,
        base: &RegisterAnalysis<S>,
        direction: Option<Direction>,
        policy: &Policy<'_>,
        mut write: impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<(), CertificateError<E>> {
        use CertificateError::*;
        let graph = base.graph();
        let items = graph.facts().instructions();
        if self.states.len() != items.len() {
            return Err(PointCount {
                expected: items.len(),
                actual: self.states.len(),
            });
        }
        let original = |i| graph.input_index(i).expect("structural point");
        for (i, rows) in self.states.iter().enumerate() {
            if let Some(state) = rows.iter().position(|row| !row.valid(&base.locations)) {
                return Err(InvalidState {
                    input: original(i),
                    state,
                });
            }
        }
        // A backedge to the entry may change every tracked cell. Always
        // restore the immutable input assignment, even at a loop header.
        for dir in [Direction::Forward, Direction::Backward] {
            if direction.is_some_and(|d| d != dir) {
                continue;
            }
            let status = Status::entry(dir, &base.locations, &base.entry);
            let mut seed = base.entry.clone();
            status.install(&base.locations, &mut seed);
            if !self.covers(0, status, &seed) {
                return Err(MissingEntry);
            }
        }
        for (i, rows) in self.states.iter().enumerate() {
            let input = original(i);
            let item = &items[i];
            let instruction = &base.instructions[i];
            let op = S::as_series(instruction);
            let repeated = is_repeat(op);
            for state in rows {
                let step = Transfer::<S> {
                    instruction,
                    point: &item.point,
                    facts: &item.semantics,
                    locations: &base.locations,
                    status: state.status(),
                    row: &state.values,
                };
                let taken = step.decision();
                let check = |out: Status, mut needed: Row| {
                    out.install(&base.locations, &mut needed);
                    for &dest in graph.successors(i).expect("structural point") {
                        // A repeat accounts for its own iteration edge.
                        // All explicit reentries, including self-loops on
                        // ordinary instructions, remain obligations.
                        if !(repeated && i == dest)
                            && step.follows(taken, items[dest].point.location)
                            && !self.covers(dest, out, &needed)
                        {
                            return Err(MissingSuccessor {
                                input,
                                successor: original(dest),
                            });
                        }
                    }
                    Ok(())
                };
                let read = |l: &L| step.read(l);
                if repeated {
                    let p = plan(op, &item.point, S::NATIVE_V30, read).map_err(
                        |(operand, kind, error)| {
                            E::from(Violation::Operand {
                                input,
                                operand,
                                kind,
                                reason: Reason::Address(error),
                            })
                        },
                    )?;
                    check_events(p, input, policy, &mut write)?;
                    check_completions(&step, p, check)?;
                } else {
                    let ops = S::operands_with(base, i, read)
                        .ok_or_else(|| E::from(Violation::Missing { input }))?;
                    policy.check_operands(input, &ops, &mut write)?;
                    let mut result = Ok(());
                    step.scalar(|out, next| {
                        if result.is_ok() {
                            result = check(out, next);
                        }
                    });
                    result?;
                }
            }
        }
        Ok(())
    }
}

fn check_events<E: From<Violation>>(
    p: Repeat,
    input: usize,
    policy: &Policy<'_>,
    write: &mut impl FnMut(usize, usize, ByteSpan) -> Result<(), E>,
) -> Result<(), E> {
    // Shorter executions are prefixes of this stream. Check all later
    // conditional accesses even when their exits will be widened.
    for (operand, event) in p.events().enumerate() {
        let kind = event.access.kind;
        policy
            .check(event.access)
            .map_err(|reason| Violation::Operand {
                input,
                operand,
                kind,
                reason,
            })?;
        if kind == AccessKind::Write {
            write(input, operand, event.access.bytes)?;
        }
    }
    Ok(())
}

fn check_completions<S: StringProfile, E>(
    step: &Transfer<'_, S>,
    p: Repeat,
    check: impl Fn(Status, Row) -> Result<(), E>,
) -> Result<(), E> {
    let lengths = p.lengths();
    if *lengths.end() == 0 {
        // A skipped instruction preserves even independently set ZF and CF.
        return check(step.status, step.row.clone());
    }
    let stop = |n: Option<u16>| {
        let end = n.map(|n| p.exit(n).expect("legal completion"));
        let mut next = step.row.clone();
        for (l, value) in step.locations.iter().zip(&mut next) {
            if step.facts.may_write::<S>(l) {
                *value = end.and_then(|e| project(e, l));
            }
        }
        let flags = end.map_or(
            Flags::Compared {
                zero: None,
                carry: None,
            },
            |e| e.flags,
        );
        if flags == Flags::Unchanged {
            return check(step.status, next);
        }
        for zero in [false, true] {
            for carry in [false, true] {
                if flags.permits((false, false), (zero, carry)) {
                    let out = Status {
                        zero: Some(zero),
                        carry: Some(carry),
                        ..step.status
                    };
                    check(out, next.clone())?;
                }
            }
        }
        Ok(())
    };
    if lengths.len() > MAX_ALTERNATIVES {
        // Only comparisons admit multiple lengths. A single unknown
        // projection covers all writes, with one row per final ordering.
        stop(None)
    } else {
        for n in lengths {
            stop(Some(n))?;
        }
        Ok(())
    }
}

// Compare the abstract test to concrete assignments. A rejected inclusion
// must also exhibit a concrete state excluded by the proposed row.
#[cfg(kani)]
#[kani::proof]
#[kani::unwind(5)]
fn string_state_inclusion() {
    let status = || Status {
        dir: if kani::any() {
            Direction::Forward
        } else {
            Direction::Backward
        },
        zero: kani::any(),
        carry: kani::any(),
    };
    let offer = status();
    let need = status();
    let row: [Option<u32>; 2] = kani::any();
    let required: [Option<u32>; 2] = kani::any();
    let models = |s: Status, cells: [Option<u32>; 2], (z, c, x, y): (bool, bool, u32, u32)| {
        s.dir == need.dir
            && s.zero.is_none_or(|b| b == z)
            && s.carry.is_none_or(|b| b == c)
            && cells[0].is_none_or(|n| n == x)
            && cells[1].is_none_or(|n| n == y)
    };
    if includes(offer, &row, need, &required) {
        let witness = kani::any();
        assert!(!models(need, required, witness) || models(offer, row, witness));
    } else {
        let witness = (
            need.zero.unwrap_or(!offer.zero.unwrap_or(false)),
            need.carry.unwrap_or(!offer.carry.unwrap_or(false)),
            required[0].unwrap_or(!row[0].unwrap_or(0)),
            required[1].unwrap_or(!row[1].unwrap_or(0)),
        );
        assert!(models(need, required, witness) && !models(offer, row, witness));
    }
}
