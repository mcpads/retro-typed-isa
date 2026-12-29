//! Verify independent entry conditions without combining their graph states.
use super::{ImageError, MappedError, MappedImage, MemoryProfile, Policy, PreparedImage};
use crate::RegisterAnalysis;
use std::{error::Error, fmt, hash::Hash};
use typed_isa_core::{FlowGraph, LocatedPoint};

/// One independent start, with no pending register results. Repeating a
/// point with different incoming values checks each assignment separately.
#[derive(Debug)]
pub struct ImageEntry<'a, S: MemoryProfile> {
    /// Full analysis point, including the profile's required context.
    pub point: S::AnalysisPoint,
    /// Registers and flags needed to resolve operands on this graph.
    pub locations: &'a [S::Location],
    /// Known initial values for a subset of the tracked locations.
    pub inputs: &'a [(S::Location, u32)],
}

/// No partial report is returned on failure.
#[derive(Debug)]
pub enum EntryErrors<E> {
    /// No starts were supplied.
    Empty,
    /// All failed cases as (declaration index, error), in input order.
    Failed(Vec<(usize, E)>),
}

impl<E: fmt::Display> fmt::Display for EntryErrors<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("empty entry inventory"),
            Self::Failed(errors) => {
                write!(f, "entry checks failed ({})", errors.len())?;
                for (index, error) in errors {
                    write!(f, "\nentry {index} failed with {error}")?;
                }
                Ok(())
            }
        }
    }
}
impl<E: Error + 'static> Error for EntryErrors<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Empty => None,
            Self::Failed(errors) => errors.first().map(|(_, e)| e as _),
        }
    }
}

/// A propagation boundary in the caller's index space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitSite {
    /// Index in the entry declarations.
    pub entry: usize,
    /// Original instruction index where propagation leaves the graph.
    pub input: usize,
    /// Original transfer index if the exit is taken after its delay slot.
    pub slot_owner: Option<usize>,
}

impl ExitSite {
    pub(super) fn new<S: MemoryProfile>(graph: &FlowGraph<S>, entry: usize, index: usize) -> Self
    where
        S::CodeLocation: Hash,
        S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    {
        Self {
            entry,
            input: graph.input_index(index).expect("graph instruction"),
            slot_owner: graph
                .slot_owner(index)
                .and_then(|owner| graph.input_index(owner)),
        }
    }
}

/// Independent graph results for a nonempty set of successful checks.
/// Inspect [Self::opaque_exits] and [Self::external_exits] for work beyond
/// these graphs. No entry or continuation is inferred.
/// The optional second parameter retains a specialized result per entry.
/// All structural queries refer to its ordinary control-flow graph.
pub struct EntryReport<S: MemoryProfile, A = RegisterAnalysis<S>> {
    analyses: Vec<A>,
    profile: std::marker::PhantomData<fn() -> S>,
    unreached: Vec<usize>,
}

impl<S: MemoryProfile, A> fmt::Debug for EntryReport<S, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EntryReport")
            .field("profile", &S::PROFILE_ID)
            .field("entries", &self.analyses.len())
            .field("unreached", &self.unreached)
            .finish_non_exhaustive()
    }
}

impl<S: MemoryProfile> AsRef<RegisterAnalysis<S>> for RegisterAnalysis<S> {
    fn as_ref(&self) -> &Self {
        self
    }
}

impl<S: MemoryProfile, A: AsRef<RegisterAnalysis<S>>> EntryReport<S, A>
where
    S::CodeLocation: Hash,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    pub(super) fn check<E>(
        count: usize,
        entries: &[ImageEntry<'_, S>],
        verify: impl Fn(usize, &ImageEntry<'_, S>) -> Result<A, E>,
    ) -> Result<Self, EntryErrors<E>> {
        if entries.is_empty() {
            return Err(EntryErrors::Empty);
        }
        let mut analyses = Vec::with_capacity(entries.len());
        let mut reached = vec![false; count];
        let mut errors = Vec::new();
        for (case, entry) in entries.iter().enumerate() {
            match verify(case, entry) {
                Ok(analysis) if errors.is_empty() => {
                    let graph = analysis.as_ref().graph();
                    for i in 0..graph.facts().instructions().len() {
                        reached[graph.input_index(i).expect("graph instruction")] = true;
                    }
                    analyses.push(analysis);
                }
                // A failure rules out a report. Keep checking later
                // entries for diagnostics without retaining their graphs.
                Ok(_) => {}
                Err(error) => {
                    analyses.clear();
                    errors.push((case, error));
                }
            }
        }
        if !errors.is_empty() {
            return Err(EntryErrors::Failed(errors));
        }
        let unreached = reached
            .into_iter()
            .enumerate()
            .filter_map(|(i, seen)| (!seen).then_some(i))
            .collect();
        Ok(Self {
            analyses,
            profile: std::marker::PhantomData,
            unreached,
        })
    }

    /// One result per declared case, in declaration order.
    pub fn analyses(&self) -> &[A] {
        &self.analyses
    }

    /// Original instruction indices reached by none of the supplied entries.
    pub fn unreached_inputs(&self) -> &[usize] {
        &self.unreached
    }

    /// Indices in an independent list of required points that were never
    /// checked as starts. This compares full points, without comparing the
    /// separate register bindings or inferring possible entry states.
    pub fn missing_points<'a>(
        &'a self,
        required: &'a [S::AnalysisPoint],
    ) -> impl Iterator<Item = usize> + 'a {
        required.iter().enumerate().filter_map(|(i, point)| {
            let started = self.analyses.iter().any(|analysis| {
                &analysis.as_ref().graph().facts().instructions()[0].point == point
            });
            (!started).then_some(i)
        })
    }

    /// Every site whose continuation could not be propagated.
    pub fn opaque_exits(&self) -> impl Iterator<Item = ExitSite> + '_ {
        self.analyses
            .iter()
            .enumerate()
            .flat_map(|(entry, analysis)| {
                let graph = analysis.as_ref().graph();
                graph
                    .opaque_exits()
                    .map(move |i| ExitSite::new(graph, entry, i))
            })
    }

    /// Known destinations outside the inventory, with their exit sites.
    pub fn external_exits(&self) -> impl Iterator<Item = (ExitSite, &S::AnalysisPoint)> {
        self.analyses
            .iter()
            .enumerate()
            .flat_map(|(entry, analysis)| {
                let graph = analysis.as_ref().graph();
                (0..graph.facts().instructions().len()).flat_map(move |i| {
                    graph
                        .external_successors(i)
                        .expect("graph instruction")
                        .iter()
                        .map(move |point| (ExitSite::new(graph, entry, i), point))
                })
            })
    }
}

impl<S: MemoryProfile> PreparedImage<'_, S>
where
    S::CodeLocation: Hash,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    /// Check every declared case under the same logical permissions.
    pub fn verify_entries(
        &self,
        entries: &[ImageEntry<'_, S>],
        policy: &Policy<'_>,
    ) -> Result<EntryReport<S>, EntryErrors<ImageError<S::SemanticError>>> {
        EntryReport::check(self.code.len(), entries, |_, e| {
            self.verify(e.point.clone(), e.locations, e.inputs, policy)
        })
    }
}

impl<S: MemoryProfile> MappedImage<'_, S>
where
    S::CodeLocation: Hash,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    /// Check every declared case under the same permissions and storage map.
    pub fn verify_entries(
        &self,
        entries: &[ImageEntry<'_, S>],
    ) -> Result<EntryReport<S>, EntryErrors<MappedError<S::SemanticError>>> {
        EntryReport::check(self.image.code.len(), entries, |_, e| {
            self.verify(e.point.clone(), e.locations, e.inputs)
        })
    }
}
