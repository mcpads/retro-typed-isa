use super::{Boundary, LimitError, Proof, StackReport, Step, Target, inventory};
use std::collections::{BTreeMap, BTreeSet};

/// Untrusted candidate peaks. Calls, budgets and entry scope are supplied
/// independently when the certificate is checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitCertificate {
    /// One exact cost for every reachable definition, keyed by entry.
    /// External and callback costs belong in the budget table.
    pub peaks: BTreeMap<u32, u32>,
}

impl LimitCertificate {
    /// Check the proposed costs directly against every outgoing call and
    /// local peak in the original proof. A claim must cover every alternative
    /// and be attained by at least one. The definition graph is already
    /// acyclic, so even zero-cost calls need no proposed ranking.
    ///
    /// Use the root, limit and budgets established by the consumer. The
    /// returned [StackReport] uses only chain steps from the checked proof.
    pub fn check(
        &self,
        proof: &Proof,
        root: u32,
        limit: u32,
        budgets: &[(Boundary, u32)],
    ) -> Result<StackReport, LimitError> {
        use LimitError::*;
        let mut required = BTreeSet::new();
        let mut definitions = BTreeSet::new();
        for caller in proof.reachable(root).ok_or(UnknownRoot(root))? {
            if let Some(sites) = proof.callbacks(caller) {
                definitions.insert(caller);
                required.extend(sites.iter().map(|c| Boundary::Callback {
                    caller,
                    site: c.site,
                    word: c.word,
                }));
            } else {
                required.insert(Boundary::External(caller));
            }
        }
        let budgets = inventory(&required, budgets)?;
        if let Some(&entry) = self.peaks.keys().find(|e| !definitions.contains(e)) {
            return Err(UnexpectedPeak(entry));
        }
        if let Some(&entry) = definitions.iter().find(|e| !self.peaks.contains_key(e)) {
            return Err(MissingPeak(entry));
        }

        let mut next = BTreeMap::new();
        // Each claim is checked locally. Child costs are the proposals,
        // regardless of address order or whether a child was visited yet.
        for (&caller, &claimed) in &self.peaks {
            let local = proof.stack(caller).unwrap().local();
            let concrete = proof.calls(caller).unwrap().iter().map(|call| {
                let target = if definitions.contains(&call.target) {
                    Target::Definition(call.target)
                } else {
                    Target::Assumed(Boundary::External(call.target))
                };
                Step {
                    caller,
                    site: call.site,
                    depth: call.depth,
                    target,
                }
            });
            let callbacks = proof.callbacks(caller).unwrap().iter().map(|call| {
                let target = Target::Assumed(Boundary::Callback {
                    caller,
                    site: call.site,
                    word: call.word,
                });
                Step {
                    caller,
                    site: call.site,
                    depth: call.depth,
                    target,
                }
            });

            let mut required = local;
            let mut witness = None;
            for step in concrete.chain(callbacks) {
                let child = match step.target {
                    Target::Definition(entry) => self.peaks[&entry],
                    Target::Assumed(key) => budgets[&key],
                };
                let total =
                    u32::try_from(u64::from(step.depth) + u64::from(child)).map_err(|_| {
                        Overflow {
                            caller,
                            site: step.site,
                        }
                    })?;
                required = required.max(total);
                if total == claimed
                    && claimed != local
                    && witness.is_none_or(|old: Step| step.site < old.site)
                {
                    witness = Some(step);
                }
            }
            if required != claimed {
                return Err(WrongPeak {
                    entry: caller,
                    claimed,
                    required,
                });
            }
            if let Some(step) = witness {
                next.insert(caller, step);
            }
        }
        StackReport::finish(root, limit, self.clone(), budgets, next)
    }
}
