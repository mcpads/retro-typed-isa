//! A guarded invariant is a union of rows, not a product of columns.
//! Each row binds all four byte registers and all eight page registers
//! together. The T state belongs to the structural graph point.

use super::{
    AnalysisPoint, HuC6280, ImageError, Location, MappedImage, PageAccess, PageImageError, PageMap,
    PagedAnalysis, Policy, PreparedImage, RegisterLocation,
    certificate::{CELLS, entry_values},
    transfer,
};
use crate::{AnalysisError, guarded::Guard, memory::hudson};
use ::huc6280::Instruction;
use std::collections::BTreeSet;
use typed_isa_core::{FlowGraph, TypedIsa};

mod check;
#[cfg(kani)]
mod proofs;
mod solve;

type Values = [Option<u8>; 12];
type Graph = FlowGraph<HuC6280>;

/// One simultaneous assignment of control flags and byte constraints.
/// Unknown cells are independent within this row. Different rows, even
/// with identical flags, can preserve correlations between registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GuardedPageState {
    /// One NZCV assignment: N = 8, Z = 4, C = 2, V = 1. No other bits.
    pub flags: u8,
    /// A, X, Y, S, MPR0 through MPR7. Each `None` permits any byte.
    pub values: [Option<u8>; 12],
}

/// Untrusted incoming states for [PreparedImage::check_guarded_page_certificate].
/// The caller cannot supply the graph, page permissions or branch outcomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedPageCertificate {
    /// One list per structural graph point in discovery order. An empty
    /// list claims that no execution reaches this point. Within a list,
    /// order is irrelevant and duplicate rows are invalid.
    pub states: Vec<Vec<GuardedPageState>>,
}

/// The structural graph, guarded arrival sets and checked data accesses.
#[derive(Debug)]
pub struct GuardedPagedAnalysis {
    graph: Graph,
    arrivals: GuardedPageCertificate,
    accesses: Vec<Vec<PageAccess>>,
}

impl GuardedPagedAnalysis {
    /// Structural graph, including both branches before flag filtering.
    pub fn graph(&self) -> &FlowGraph<HuC6280> {
        &self.graph
    }

    /// Export the inferred rows in ascending (flags, values) order.
    pub fn certificate(&self) -> GuardedPageCertificate {
        self.arrivals.clone()
    }

    /// Checked pieces at one graph index, or `None` outside the graph.
    /// For each distinct values tuple in lexicographic order, append its
    /// scalar operands or complete transfer trace. Tuples differing only
    /// in flags share one trace. No list implies a joint execution.
    pub fn accesses(&self, index: usize) -> Option<&[PageAccess]> {
        self.accesses.get(index).map(Vec::as_slice)
    }
}

impl PreparedImage<'_, HuC6280> {
    /// Check [Self::verify_pages] obligations with correlated register
    /// and bank values on feasible NZCV paths. Initial flags admit all
    /// sixteen assignments. Unknown predicates keep both internal arms.
    ///
    /// Each point and flag assignment retains up to [crate::MAX_ALTERNATIVES]
    /// different tuples. On overflow it keeps only bytes common to every
    /// tuple, discarding further conflicting constants monotonically.
    /// This can cause conservative rejection. External exits, devices and
    /// installed bytes remain the caller's responsibility.
    ///
    /// The transfer reporting limit is [PagedAnalysis::MAX_TRANSFER_ACCESSES].
    /// For validation without access lists use [Self::check_guarded_pages].
    #[doc = concat!("\n# Correlated page and stack values\n\n```rust\n",
        include_str!("../../../../../examples/checked_guarded_pages.rs"), "\n```")]
    pub fn verify_guarded_pages(
        &self,
        entry: AnalysisPoint,
        registers: &[(RegisterLocation, u8)],
        pages: PageMap,
        logical: &Policy<'_>,
        bus: &Policy<'_>,
    ) -> Result<GuardedPagedAnalysis, PageImageError> {
        let mut accesses = Vec::new();
        let (graph, arrivals) =
            self.guarded_pages(entry, registers, pages, logical, bus, Some(&mut accesses))?;
        Ok(GuardedPagedAnalysis {
            graph,
            arrivals,
            accesses,
        })
    }

    /// Check the same obligations as [Self::verify_guarded_pages] without
    /// retaining access lists or applying the transfer reporting limit.
    /// Returns a proposal for [Self::check_guarded_page_certificate].
    pub fn check_guarded_pages(
        &self,
        entry: AnalysisPoint,
        registers: &[(RegisterLocation, u8)],
        pages: PageMap,
        logical: &Policy<'_>,
        bus: &Policy<'_>,
    ) -> Result<GuardedPageCertificate, PageImageError> {
        Ok(self
            .guarded_pages(entry, registers, pages, logical, bus, None)?
            .1)
    }

    fn guarded_pages(
        &self,
        entry: AnalysisPoint,
        registers: &[(RegisterLocation, u8)],
        pages: PageMap,
        logical: &Policy<'_>,
        bus: &Policy<'_>,
        report: Option<&mut Vec<Vec<PageAccess>>>,
    ) -> Result<(Graph, GuardedPageCertificate), PageImageError> {
        let inventory = self.map_inventory(&pages.windows(0), logical)?;
        let graph = self.page_graph(entry)?;
        let arrivals = solve::infer(&graph, self.code, entry_values(registers, pages)?);
        inventory.check_rows(&graph, &arrivals, pages, bus, report)?;
        Ok((graph, arrivals))
    }

    fn page_graph(&self, entry: AnalysisPoint) -> Result<Graph, PageImageError> {
        let graph = Graph::propagate(self.code, entry)
            .map_err(|e| PageImageError::Image(ImageError::Analysis(AnalysisError::Flow(e))))?;
        for index in 0..graph.facts().instructions().len() {
            let input = graph.input_index(index).expect("graph instruction");
            HuC6280::form(&self.code[input].1).map_err(|_| {
                PageImageError::Image(ImageError::Analysis(AnalysisError::Encoding(input)))
            })?;
        }
        Ok(graph)
    }
}

fn cell(location: &Location) -> Option<usize> {
    CELLS.iter().position(|l| l == location)
}

fn value(values: &Values, location: &Location) -> Option<u32> {
    values[cell(location)?].map(u32::from)
}

impl MappedImage<'_, HuC6280> {
    // NZCV does not affect a HuC6280 address once the T context and
    // the byte tuple are fixed. In particular, 16 assignments need not
    // repeat the same 65,536-byte transfer.
    fn check_rows(
        &self,
        graph: &Graph,
        arrivals: &GuardedPageCertificate,
        pages: PageMap,
        bus: &Policy<'_>,
        mut report: Option<&mut Vec<Vec<PageAccess>>>,
    ) -> Result<(), PageImageError> {
        let mut remaining = PagedAnalysis::MAX_TRANSFER_ACCESSES;
        for (index, item) in graph.facts().instructions().iter().enumerate() {
            let input = graph.input_index(index).expect("graph instruction");
            let op = &self.image.code[input].1;
            let block = transfer::is_transfer(op);
            let mut accesses = Vec::new();
            let mut visit = |access| {
                if report.is_some() {
                    if block {
                        remaining = remaining
                            .checked_sub(1)
                            .ok_or(PageImageError::TransferLimit { input })?;
                    }
                    accesses.push(access);
                }
                Ok(())
            };
            let tuples: BTreeSet<_> = arrivals.states[index]
                .iter()
                .map(|row| &row.values)
                .collect();
            for values in tuples {
                let words = values.map(|v| v.map(u32::from));
                let read = |l: &Location| words[cell(l)?].as_ref().map(std::slice::from_ref);
                self.check_fetch(input, pages, read)?;
                if block {
                    self.check_transfer(input, op, read, bus, &mut visit)?;
                } else {
                    let operands =
                        hudson::scalar(&item.semantics.location_accesses, |l| value(values, l));
                    self.check_scalar(input, &operands, read, bus, &mut visit)?;
                }
            }
            if let Some(rows) = report.as_mut() {
                rows.push(accesses);
            }
        }
        Ok(())
    }
}
