use super::{Boundary, LimitCertificate, LimitError, Proof, StackReport, Step, Target, inventory};
use std::collections::{BTreeMap, BTreeSet};

// Explicit postorder keeps long call chains off the host stack. A shared
// body contributes one peak, however many sites suspend frames above it.
fn scope(proof: &Proof, root: u32) -> Result<(Vec<u32>, BTreeSet<Boundary>), LimitError> {
    if proof.stack(root).is_none() {
        return Err(LimitError::UnknownRoot(root));
    }
    let mut required = BTreeSet::new();
    let mut order = Vec::new();
    let mut seen = BTreeSet::new();
    let mut work = vec![(root, false)];
    while let Some((caller, expanded)) = work.pop() {
        if expanded {
            order.push(caller);
        } else if seen.insert(caller) {
            work.push((caller, true));
            for edge in proof.calls(caller).unwrap() {
                if proof.stack(edge.target).is_some() {
                    work.push((edge.target, false));
                } else {
                    required.insert(Boundary::External(edge.target));
                }
            }
            for edge in proof.callbacks(caller).unwrap() {
                required.insert(Boundary::Callback {
                    caller,
                    site: edge.site,
                    word: edge.word,
                });
            }
        }
    }
    Ok((order, required))
}

struct Maximum {
    peak: u32,
    step: Option<Step>,
}

impl Maximum {
    fn include(&mut self, step: Step, child: u32) -> Result<(), LimitError> {
        let total = step.depth.checked_add(child).ok_or(LimitError::Overflow {
            caller: step.caller,
            site: step.site,
        })?;
        if total > self.peak
            || (total == self.peak && self.step.is_some_and(|old| step.site < old.site))
        {
            self.peak = total;
            self.step = Some(step);
        }
        Ok(())
    }
}

impl Proof {
    /// Check an inclusive stack limit in bytes from this definition's SP.
    /// Supply exactly one budget for every reachable external target and
    /// every guarded callback site. Each budget bounds the callee's entire
    /// additional stack below the SP after the calling slot.
    ///
    /// Caller-owned arguments already in a suspended frame count once.
    /// Repeated calls use their own depths. All sums must fit in a u32.
    /// Return a conditional [StackReport] without changing the closed bounds
    /// established by [super::super::StackUsage::bound].
    #[cfg_attr(feature = "psx-r3000a-core", doc = concat!(
        "\n# Two PSX calls and a mirrored stack\n\n```rust\n",
        include_str!("../../../examples/checked_call_limits.rs"), "\n```"
    ))]
    pub fn verify_stack_limit(
        &self,
        root: u32,
        limit: u32,
        budgets: &[(Boundary, u32)],
    ) -> Result<StackReport, LimitError> {
        let (order, required) = scope(self, root)?;
        let budgets = inventory(&required, budgets)?;
        let mut peaks = BTreeMap::new();
        let mut next = BTreeMap::new();
        for caller in order {
            let mut best = Maximum {
                peak: self.stack(caller).unwrap().local(),
                step: None,
            };
            for call in self.calls(caller).unwrap() {
                let (target, cost) = if let Some(&child) = peaks.get(&call.target) {
                    (Target::Definition(call.target), child)
                } else {
                    let key = Boundary::External(call.target);
                    (Target::Assumed(key), budgets[&key])
                };
                best.include(
                    Step {
                        caller,
                        site: call.site,
                        depth: call.depth,
                        target,
                    },
                    cost,
                )?;
            }
            for call in self.callbacks(caller).unwrap() {
                let key = Boundary::Callback {
                    caller,
                    site: call.site,
                    word: call.word,
                };
                best.include(
                    Step {
                        caller,
                        site: call.site,
                        depth: call.depth,
                        target: Target::Assumed(key),
                    },
                    budgets[&key],
                )?;
            }
            peaks.insert(caller, best.peak);
            if let Some(step) = best.step {
                next.insert(caller, step);
            }
        }
        StackReport::finish(root, limit, LimitCertificate { peaks }, budgets, next)
    }
}

// A shared callee reached at two distinct sites. The live depth can
// differ, and the larger site is considered first to test tie handling.
// Compare to an ordering over mathematical chain lengths in u64.
#[cfg(kani)]
#[kani::proof]
fn repeated_target_costs() {
    let local: u32 = kani::any();
    let child: u32 = kani::any();
    let a: u32 = kani::any();
    let b: u32 = kani::any();
    kani::assume(a <= local && b <= local);
    let at = |site, depth| Step {
        caller: 0,
        site,
        depth,
        target: Target::Assumed(Boundary::External(128)),
    };
    let left = at(4, a);
    let right = at(8, b);
    let mut best = Maximum {
        peak: local,
        step: None,
    };
    let result = best
        .include(right, child)
        .and_then(|()| best.include(left, child));
    let costs = [
        u64::from(local),
        u64::from(a) + u64::from(child),
        u64::from(b) + u64::from(child),
    ];
    let peak = costs[0].max(costs[1]).max(costs[2]);
    assert_eq!(result.is_ok(), peak <= u64::from(u32::MAX));
    if result.is_ok() {
        assert_eq!(u64::from(best.peak), peak);
        let selected = if peak == costs[0] {
            None
        } else if peak == costs[1] {
            Some(left)
        } else {
            Some(right)
        };
        assert_eq!(best.step, selected);
    }
}
