//! Optional coverage and readiness checks on the graphs that passed the
//! memory policy. Never infer external code, input values or return sites.
use super::{
    ByteSpan, EntryErrors, EntryReport, ExitSite, ImageAddress, ImageEntry, ImageError,
    MappedError, MappedImage, MemoryProfile, Policy, PreparedImage,
};
use crate::{PendingRead, RegisterAnalysis};
use std::{error::Error, hash::Hash};
use typed_isa_core::{ControlAction, ControlTarget, LocatedPoint, StaticSemantics};

/// One precise way to leave the current graph. The caller owns all code,
/// targets and state beyond the boundary. The two return forms use the
/// profile's own description of the destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllowedExit<P, I> {
    /// Exact successor outside the image, including a sequential successor.
    External(P),
    /// Unlinked transfer through a specific indirect operand.
    Indirect(I),
    /// Dedicated subroutine return.
    Return(I),
    /// Dedicated exception return.
    ExceptionReturn(I),
    /// Unconditional direct call. The caller guarantees that the callee
    /// returns under the named entry assumptions, with no pending results.
    Call {
        /// Callee point including the effects of any executed delay slot.
        target: P,
        /// Index of a separate entry at the architectural return site.
        resume_entry: usize,
    },
}

type Rule<S> = (
    ExitSite,
    AllowedExit<<S as StaticSemantics>::AnalysisPoint, <S as StaticSemantics>::IndirectTarget>,
);

/// Exact, single-use approvals. Stale and duplicate declarations fail.
/// Start with [Default] for no approvals.
pub struct ImageContract<'a, S: MemoryProfile> {
    /// One rule per terminal edge or summarized call, after any slot.
    pub exits: &'a [Rule<S>],
    /// Individual intentional old reads, each paired with the entry index.
    /// No declaration can excuse a conflicting write or an unfinished exit.
    pub old_reads: &'a [(usize, PendingRead<S::Location>)],
}
impl<S: MemoryProfile> Default for ImageContract<'_, S> {
    fn default() -> Self {
        Self {
            exits: &[],
            old_reads: &[],
        }
    }
}

/// Why the complete-image check failed. Input indices always refer to the
/// original inventory, even at a delay slot or a join.
#[derive(Debug, thiserror::Error)]
pub enum CompletionError<E: Error + 'static, L> {
    /// Ordinary entry, image or memory verification failed.
    #[error(transparent)]
    Entries(#[from] EntryErrors<E>),
    /// No entry reached this instruction.
    #[error("unreached input {0}")]
    Unreached(usize),
    /// An instruction may read before the result becomes visible.
    #[error("entry {entry} has an unapproved old read {read:?}")]
    Pending {
        /// Entry declaration index.
        entry: usize,
        /// Exact producer and consumer in the original inventory.
        read: PendingRead<L>,
    },
    /// A pending write would cross a boundary.
    #[error("pending {location:?} at {site:?}")]
    PendingExit {
        /// Exit after the producer.
        site: ExitSite,
        /// Destination of the pending result.
        location: L,
    },
    /// Profile loss, a conditional opaque transfer or another unmodeled exit.
    #[error("unsupported exit at {0:?}")]
    Unsupported(ExitSite),
    /// No exact declaration for one outgoing edge.
    #[error("missing exit approval at {0:?}")]
    MissingExit(ExitSite),
    /// A named external target starts in code or a literal, or its first
    /// byte could not be mapped to establish that it is outside.
    #[error("unproved external destination at {0:?}")]
    Target(ExitSite),
    /// Missing or incorrect independent continuation, including its state.
    #[error("missing or mismatched return entry at {0:?}")]
    Resume(ExitSite),
    /// This node cannot reach any approved terminal, even via return entries.
    #[error("no path to an approved exit from {0:?}")]
    NoExit(ExitSite),
    /// Unused index in [ImageContract::exits].
    #[error("unused exit declaration {0}")]
    UnusedExit(usize),
    /// Unused index in [ImageContract::old_reads].
    #[error("unused old-read declaration {0}")]
    UnusedRead(usize),
}

pub(super) type Checked<S, E, A = RegisterAnalysis<S>> =
    Result<EntryReport<S, A>, CompletionError<E, <S as StaticSemantics>::Location>>;

impl<S: MemoryProfile> PreparedImage<'_, S>
where
    S::CodeLocation: Hash + ImageAddress,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    /// Check every entry, then require inventory coverage, exact boundaries
    /// and ready registers on those same graphs. This proves neither
    /// termination nor the behavior of external code.
    pub fn verify_complete(
        &self,
        entries: &[ImageEntry<'_, S>],
        policy: &Policy<'_>,
        contract: &ImageContract<'_, S>,
    ) -> Checked<S, ImageError<S::SemanticError>> {
        self.verify_entries(entries, policy)?
            .complete(contract, |byte| self.fixed(byte).is_none())
    }
}

impl<S: MemoryProfile> MappedImage<'_, S>
where
    S::CodeLocation: Hash + ImageAddress,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    /// As [PreparedImage::verify_complete], including write aliases. Also
    /// require the first byte of each direct external target to map outside
    /// the storage of every instruction and literal.
    pub fn verify_complete(
        &self,
        entries: &[ImageEntry<'_, S>],
        contract: &ImageContract<'_, S>,
    ) -> Checked<S, MappedError<S::SemanticError>> {
        self.verify_entries(entries)?
            .complete(contract, |byte| self.external(byte))
    }
}

// Consume rules one at a time. Two outgoing direct edges can share a site.
fn claim<T>(rules: &[T], used: &mut [bool], matches: impl Fn(&T) -> bool) -> Option<usize> {
    let i = rules
        .iter()
        .enumerate()
        .position(|(i, r)| !used[i] && matches(r))?;
    used[i] = true;
    Some(i)
}

impl<S: MemoryProfile, R: AsRef<RegisterAnalysis<S>>> EntryReport<S, R>
where
    S::CodeLocation: Hash + ImageAddress,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    pub(super) fn complete<E: Error + 'static>(
        self,
        contract: &ImageContract<'_, S>,
        external: impl Fn(ByteSpan) -> bool,
    ) -> Checked<S, E, R> {
        use CompletionError::*;
        if let Some(&i) = self.unreached_inputs().first() {
            return Err(Unreached(i));
        }
        let graphs = self.analyses();
        let mut resumes = vec![Vec::new(); graphs.len()];
        let mut terminal = Vec::new();
        let mut exits = vec![false; contract.exits.len()];
        let mut old = vec![false; contract.old_reads.len()];
        for (entry, a) in graphs.iter().enumerate() {
            let a = a.as_ref();
            let g = a.graph();
            for read in a.pending_reads() {
                if claim(contract.old_reads, &mut old, |(case, r)| {
                    *case == entry && r == read
                })
                .is_none()
                {
                    return Err(Pending {
                        entry,
                        read: read.clone(),
                    });
                }
            }
            let site = |i| ExitSite::new(g, entry, i);
            let ready = |i| match a.delayed_write(i) {
                Some(l) => Err(PendingExit {
                    site: site(i),
                    location: l.clone(),
                }),
                None => Ok(()),
            };
            // A conditional call can share a slot with a known external
            // fallthrough. Reject its opaque arm before asking for exit rules.
            for i in g.opaque_exits() {
                let s = site(i);
                ready(i)?;
                let id = self.boundary::<E>(entry, i, contract, &mut exits)?;
                let rule = &contract.exits[id].1;
                if let AllowedExit::Call {
                    target,
                    resume_entry,
                } = rule
                {
                    Self::outside::<E>(s, target, &external)?;
                    resumes[*resume_entry].push((entry, i));
                } else {
                    terminal.push((entry, i));
                }
            }
            for i in 0..g.facts().instructions().len() {
                for dest in g.external_successors(i).expect("graph instruction") {
                    ready(i)?;
                    let rule = AllowedExit::External(dest.clone());
                    claim(contract.exits, &mut exits, |(s, e)| {
                        *s == site(i) && e == &rule
                    })
                    .ok_or(MissingExit(site(i)))?;
                    Self::outside::<E>(site(i), dest, &external)?;
                    terminal.push((entry, i));
                }
            }
        }
        if let Some(i) = exits.iter().position(|used| !*used) {
            return Err(UnusedExit(i));
        }
        if let Some(i) = old.iter().position(|used| !*used) {
            return Err(UnusedRead(i));
        }
        if let Some(site) = self.no_exit(&resumes, terminal) {
            return Err(NoExit(site));
        }
        Ok(self)
    }

    fn outside<E: Error + 'static>(
        s: ExitSite,
        dest: &S::AnalysisPoint,
        external: &impl Fn(ByteSpan) -> bool,
    ) -> Result<(), CompletionError<E, S::Location>> {
        if dest
            .code_location()
            .instruction_bytes(1)
            .filter(|s| s.last() <= S::MAX_IMAGE_BYTE)
            .is_some_and(external)
        {
            Ok(())
        } else {
            Err(CompletionError::Target(s))
        }
    }

    fn boundary<E: Error + 'static>(
        &self,
        entry: usize,
        i: usize,
        contract: &ImageContract<'_, S>,
        used: &mut [bool],
    ) -> Result<usize, CompletionError<E, S::Location>> {
        use CompletionError::*;
        use ControlAction as A;
        use ControlTarget::{Direct, Indirect};
        let g = self.analyses()[entry].as_ref().graph();
        let site = ExitSite::new(g, entry, i);
        let owner = g.slot_owner(i).unwrap_or(i);
        let items = g.facts().instructions();
        let facts = &items[owner].semantics;
        let flow = &facts.control_flow;
        if flow.fallthrough.is_some()
            || S::invalidates_fallthrough_profile(&facts.location_accesses)
        {
            return Err(Unsupported(site));
        }
        let after = |p: &S::AnalysisPoint| {
            if owner == i {
                p.clone()
            } else {
                let f = &items[i].semantics.control_flow;
                S::after_delay_slot(p.clone(), f.fallthrough.as_ref().expect("ordinary slot"))
            }
        };
        let expected = match &flow.action {
            A::Transfer {
                target: Indirect(t),
            } => AllowedExit::Indirect(t.clone()),
            A::Return { target } => AllowedExit::Return(target.clone()),
            A::ExceptionReturn { target } => AllowedExit::ExceptionReturn(target.clone()),
            A::LinkedTransfer {
                target: Direct(t),
                return_site,
            } => {
                let target = after(t);
                let id = claim(contract.exits, used, |(s, rule)| {
                    *s == site
                        && matches!(rule, AllowedExit::Call { target: t, .. } if t == &target)
                })
                .ok_or(MissingExit(site))?;
                let rule = &contract.exits[id].1;
                let AllowedExit::Call { resume_entry, .. } = rule else {
                    unreachable!()
                };
                let Some(a) = self.analyses().get(*resume_entry) else {
                    return Err(Resume(site));
                };
                if entry == *resume_entry
                    || a.as_ref().graph().facts().instructions()[0].point != after(return_site)
                {
                    return Err(Resume(site));
                }
                return Ok(id);
            }
            _ => return Err(Unsupported(site)),
        };
        let k = claim(contract.exits, used, |(s, e)| *s == site && e == &expected)
            .ok_or(MissingExit(site))?;
        Ok(k)
    }

    // Reverse reachability crosses only the explicitly paired calls.
    // A cycle with an exit is allowed. This is not a termination proof.
    fn no_exit(
        &self,
        resumes: &[Vec<(usize, usize)>],
        mut work: Vec<(usize, usize)>,
    ) -> Option<ExitSite> {
        let all = self.analyses();
        let mut live: Vec<_> = all
            .iter()
            .map(|a| vec![false; a.as_ref().graph().facts().instructions().len()])
            .collect();
        while let Some((entry, i)) = work.pop() {
            if std::mem::replace(&mut live[entry][i], true) {
                continue;
            }
            let g = all[entry].as_ref().graph();
            work.extend(g.predecessors(i).unwrap().iter().map(|&j| (entry, j)));
            if i == 0 {
                work.extend_from_slice(&resumes[entry]);
            }
        }
        live.iter().enumerate().find_map(|(entry, nodes)| {
            let i = nodes.iter().position(|ok| !*ok)?;
            Some(ExitSite::new(all[entry].as_ref().graph(), entry, i))
        })
    }
}

// Two different entry sites may name the same external PC. Compare the
// production matcher to a permutation of the independent entry numbers.
#[cfg(kani)]
#[kani::proof]
#[kani::unwind(4)]
fn two_entry_approvals() {
    let a: u8 = kani::any();
    let b: u8 = kani::any();
    let rules = [a, b];
    let mut used = [false; 2];
    let zero = claim(&rules, &mut used, |x| *x == 0);
    let one = claim(&rules, &mut used, |x| *x == 1);
    assert_eq!(
        zero.is_some() && one.is_some() && used == [true; 2],
        (a == 0 && b == 1) || (b == 0 && a == 1)
    );
    if zero.is_some() && one.is_some() {
        assert!(claim(&rules, &mut used, |_| true).is_none());
        assert_ne!(zero, one);
    }
}
