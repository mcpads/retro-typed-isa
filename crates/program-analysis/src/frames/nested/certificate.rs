//! Check every local obligation against a fixed proposal. No dependency
//! solver, reverse call list or candidate-provided edge is used here.
use super::{CallError, CallStep, Cost, Routine, StackBounds, bounds};
use std::collections::HashMap;
use typed_isa_core::{LocatedPoint, StaticSemantics};

/// Proposed bound for one original routine, excluding its incoming record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StackClaim {
    /// Additional bytes at the most expensive local observation or call.
    pub peak: u32,
    /// Strictly greater than the rank of every callee, even for a free call.
    pub rank: usize,
}

/// Untrusted data. Check against the exact locally certified bodies before use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallCertificate {
    /// One proposal per routine, in supplied order.
    pub claims: Vec<StackClaim>,
}

/// A failed interface check or a false claim about the structural maximum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CallCertificateError {
    /// The inventory, call contract or stack capacity failed to check.
    #[error(transparent)]
    Calls(#[from] CallError),
    /// Mismatched routine and certificate inventories.
    #[error("expected {expected} routine claims, received {actual}")]
    Shape {
        /// Number of supplied bodies.
        expected: usize,
        /// Number of proposals.
        actual: usize,
    },
    /// This call fails to decrease the proposed rank.
    #[error("rank does not decrease at {0:?}")]
    Rank(CallStep),
    /// This suspended caller and its callee exceed the proposed peak.
    #[error("call exceeds claimed stack peak at {0:?}")]
    TooSmall(CallStep),
    /// The local peak is larger, or no local depth or call attains the claim.
    #[error("unjustified stack peak at routine {0}")]
    Peak(usize),
}

impl StackBounds {
    /// Export costs and a well-founded ordering for [CallCertificate::check].
    pub fn certificate(&self) -> CallCertificate {
        CallCertificate {
            claims: self
                .costs
                .iter()
                .map(|c| StackClaim {
                    peak: c.peak,
                    rank: c.rank,
                })
                .collect(),
        }
    }
}

impl CallCertificate {
    /// Reconstruct trusted bounds and one attaining chain per entry in a
    /// single pass through the locally checked calls. All call targets
    /// must match in full context and every site must decrease in rank.
    /// This checks structural stack usage. Use [StackBounds::verify_storage]
    /// separately to place a stack.
    pub fn check<S, R, K>(
        &self,
        routines: &[Routine<S, R, K>],
    ) -> Result<StackBounds, CallCertificateError>
    where
        S: StaticSemantics,
        S::AnalysisPoint: LocatedPoint,
        R: Eq,
        K: Eq,
    {
        use CallCertificateError::*;
        if routines.is_empty() {
            return Err(Calls(CallError::Empty));
        }
        if routines.len() != self.claims.len() {
            return Err(Shape {
                expected: routines.len(),
                actual: self.claims.len(),
            });
        }
        let mut entries = HashMap::new();
        let code = super::Code::linked(routines.iter().map(|r| &r.code));
        for (i, body) in routines.iter().enumerate() {
            entries.insert(body.entry.code_location(), i);
        }
        bounds::check_disjoint(&code.spans).map_err(CallError::Layout)?;
        let mut checked = Vec::with_capacity(routines.len());
        for (caller, body) in routines.iter().enumerate() {
            let proposed = self.claims[caller];
            if body.local.peak > proposed.peak {
                return Err(Peak(caller));
            }
            let mut next = None;
            // The local proof owns one sorted contract per original call.
            // The certificate supplies neither the call count nor its cost.
            for (i, &(input, depth)) in body.local.calls.iter().enumerate() {
                let contract = &body.sites[i];
                let callee = entries
                    .get(&contract.target.code_location())
                    .copied()
                    .filter(|&id| routines[id].entry == contract.target)
                    .ok_or(CallError::Missing { caller, input })?;
                let step = CallStep {
                    caller,
                    input,
                    depth,
                    callee,
                    record: contract.record,
                };
                let target = &routines[callee];
                if contract.returns != target.returns
                    || contract
                        .preserves
                        .iter()
                        .any(|r| !target.preserves.contains(r))
                {
                    return Err(Calls(CallError::Contract(step)));
                }
                if check_edge(
                    step,
                    proposed,
                    self.claims[callee],
                    body.alignment,
                    target.alignment,
                    body.limit,
                )? && body.local.peak < proposed.peak
                    && next.is_none()
                {
                    next = Some(step);
                }
            }
            if body.local.peak != proposed.peak && next.is_none() {
                return Err(Peak(caller));
            }
            checked.push(Cost {
                peak: proposed.peak,
                rank: proposed.rank,
                next,
                stack: body.stack,
                alignment: body.alignment,
            });
        }
        Ok(StackBounds {
            costs: checked,
            code,
        })
    }
}

// An attaining edge must pass all checks too. Certified body alignments
// are nonzero powers of two. Use wide arithmetic even for hostile claims.
fn check_edge(
    step: CallStep,
    parent: StackClaim,
    child: StackClaim,
    alignment: u32,
    required: u32,
    limit: u32,
) -> Result<bool, CallCertificateError> {
    use CallCertificateError::*;
    if parent.rank <= child.rank {
        return Err(Rank(step));
    }
    let suspended = u64::from(step.depth) + u64::from(step.record);
    if alignment < required || suspended & u64::from(required - 1) != 0 {
        return Err(Calls(CallError::Alignment(step)));
    }
    let cost = suspended + u64::from(child.peak);
    if cost > u64::from(limit) {
        return Err(Calls(CallError::Capacity(step)));
    }
    if cost > u64::from(parent.peak) {
        return Err(TooSmall(step));
    }
    Ok(cost == u64::from(parent.peak))
}

#[cfg(kani)]
#[kani::proof]
fn call_claim_includes_all_costs() {
    let step = CallStep {
        caller: 0,
        input: 0,
        callee: 1,
        depth: kani::any(),
        record: kani::any(),
    };
    let parent = StackClaim {
        peak: kani::any(),
        rank: kani::any(),
    };
    let child = StackClaim {
        peak: kani::any(),
        rank: kani::any(),
    };
    let a: u8 = kani::any();
    let b: u8 = kani::any();
    kani::assume(a < 32 && b < 32);
    let limit: u32 = kani::any();
    let actual = check_edge(step, parent, child, 1u32 << a, 1u32 << b, limit).ok();
    let expected = step
        .depth
        .checked_add(step.record)
        .filter(|d| child.rank < parent.rank && a >= b && d >> b << b == *d)
        .and_then(|d| d.checked_add(child.peak))
        .filter(|&x| x <= limit.min(parent.peak))
        .map(|x| x == parent.peak);
    assert_eq!(actual, expected);
}
