//! Inductive check over HuC6280 byte registers. The graph, initial
//! mapping, permissions and fixed inventory belong to the verifier.
use super::{
    Accumulator, AnalysisPoint, HuC6280, ImageError, MappedImage, Mpr, PageImageError, PageMap,
    PagedAnalysis, Policy, PreparedImage, Register, RegisterAnalysis, RegisterLocation,
    StackPointer, X, Y, transfer,
};
use crate::{
    AnalysisError, RegisterProfile, choices,
    memory::{CertificateError, Violation, hudson},
};
use ::huc6280::{Instruction, Location, Mnemonic, Operand};
use typed_isa_core::{FlowGraph, ProfileSemantics, TypedIsa};

#[cfg(kani)]
mod proofs;

const A: Location = Register(Accumulator);
pub(super) const CELLS: [Location; 12] = [
    A,
    Register(X),
    Register(Y),
    Register(StackPointer),
    Mpr(0),
    Mpr(1),
    Mpr(2),
    Mpr(3),
    Mpr(4),
    Mpr(5),
    Mpr(6),
    Mpr(7),
];

/// The number in [CertificateError::InvalidState] names the invalid
/// register for a [PageCertificate] (A, X, Y, S, MPR0 through MPR7)
/// or the invalid row for a [super::GuardedPageCertificate]. Both are
/// zero based.
pub type PageCertificateError = CertificateError<PageImageError>;

/// A product of twelve independent domains at one instruction boundary.
/// `Some` holds a strictly increasing, nonempty list of possible bytes.
/// `None` is unknown. Only unknown can cover a missing input or an
/// unsupported result, including when a claim lists all 256 bytes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageClaim {
    /// Incoming accumulator.
    pub a: Option<Vec<u8>>,
    /// Incoming X.
    pub x: Option<Vec<u8>>,
    /// Incoming Y.
    pub y: Option<Vec<u8>>,
    /// Incoming stack pointer.
    pub s: Option<Vec<u8>>,
    /// Bank numbers for pages zero through seven.
    pub mpr: [Option<Vec<u8>>; 8],
}

/// Untrusted arrival sets. No control edges, entry constants or access
/// permissions can be supplied by this table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageCertificate {
    /// One proposal per structural graph point in discovery order.
    pub states: Vec<PageClaim>,
}

impl PagedAnalysis {
    /// Export the incoming domains for [PreparedImage::check_page_certificate].
    pub fn certificate(&self) -> PageCertificate {
        PageCertificate::from_analysis(self.ordinary())
    }
}

impl PageCertificate {
    /// Propose domains from an ordinary analysis, including the result
    /// of [PreparedImage::check_pages]. Untracked locations are unknown.
    pub fn from_analysis(analysis: &RegisterAnalysis<HuC6280>) -> Self {
        let count = analysis.graph().facts().instructions().len();
        let states = (0..count)
            .map(|i| {
                let values = |l| {
                    analysis
                        .values_before(i, &l)?
                        .iter()
                        .map(|&n| u8::try_from(n).ok())
                        .collect::<Option<Vec<_>>>()
                };
                PageClaim {
                    a: values(A),
                    x: values(Register(X)),
                    y: values(Register(Y)),
                    s: values(Register(StackPointer)),
                    mpr: std::array::from_fn(|page| values(Mpr(page as u8))),
                }
            })
            .collect();
        Self { states }
    }
}

fn valid(values: &[u8]) -> bool {
    !values.is_empty() && values.len() <= 256 && values.windows(2).all(|w| w[0] < w[1])
}

// The proposal has been validated. Unknown is the greatest element.
// No claim for a particular register can stand in for another register.
fn covers(proposed: Option<&[u8]>, needed: Option<&[u8]>) -> bool {
    let Some(allowed) = proposed else { return true };
    needed.is_some_and(|set| set.iter().all(|b| allowed.binary_search(b).is_ok()))
}

// A TAM writes the *same incoming accumulator* to every selected page.
// All other page cells keep their own value. The graph has already
// checked that TMA names exactly one register.
pub(super) fn source(dst: Location, mnemonic: Mnemonic, mask: u8) -> Option<Location> {
    match (mnemonic, dst) {
        (Mnemonic::Tam, Mpr(k @ 0..=7)) if mask & (1 << k) != 0 => Some(A),
        (_, Mpr(_)) => Some(dst),
        (Mnemonic::Tma, Register(Accumulator)) if mask.is_power_of_two() => {
            Some(Mpr(mask.trailing_zeros() as u8))
        }
        _ => None,
    }
}

// Entry bytes come exclusively from the verifier's inputs. Neither
// kind of certificate may choose values for missing inputs.
pub(super) fn entry_values(
    registers: &[(RegisterLocation, u8)],
    pages: PageMap,
) -> Result<[Option<u8>; 12], PageImageError> {
    for (i, (r, _)) in registers.iter().enumerate() {
        if registers[..i].iter().any(|(other, _)| r == other) {
            return Err(PageImageError::Image(ImageError::Analysis(
                AnalysisError::Input(i),
            )));
        }
    }
    Ok(CELLS.map(|cell| match cell {
        Register(r) => registers.iter().find(|(key, _)| *key == r).map(|&(_, b)| b),
        Mpr(k) => pages.registers()[k as usize],
        _ => unreachable!(),
    }))
}

impl PageClaim {
    fn values(&self, location: Location) -> Option<&[u8]> {
        match location {
            Register(Accumulator) => self.a.as_deref(),
            Register(X) => self.x.as_deref(),
            Register(Y) => self.y.as_deref(),
            Register(StackPointer) => self.s.as_deref(),
            Mpr(i) => self.mpr.get(i as usize)?.as_deref(),
            _ => None,
        }
    }

    fn validate(&self, input: usize) -> Result<(), PageCertificateError> {
        for (state, cell) in CELLS.into_iter().enumerate() {
            if self.values(cell).is_some_and(|s| !valid(s)) {
                return Err(CertificateError::InvalidState { input, state });
            }
        }
        Ok(())
    }

    fn contains_entry(
        &self,
        registers: &[(RegisterLocation, u8)],
        pages: PageMap,
    ) -> Result<(), PageCertificateError> {
        for (cell, initial) in CELLS.into_iter().zip(entry_values(registers, pages)?) {
            if !covers(
                self.values(cell),
                initial.as_ref().map(std::slice::from_ref),
            ) {
                return Err(CertificateError::MissingEntry);
            }
        }
        Ok(())
    }

    fn wide(&self) -> Inputs {
        Inputs(CELLS.map(|l| {
            self.values(l)
                .map(|v| v.iter().copied().map(u32::from).collect())
        }))
    }

    fn closed_to(
        &self,
        dest: &Self,
        op: &Instruction,
        at: &AnalysisPoint,
        facts: &ProfileSemantics<HuC6280>,
        values: &Inputs,
    ) -> bool {
        let mask = if let Operand::Byte(n) = op.operand() {
            n
        } else {
            0
        };
        CELLS.into_iter().all(|l| {
            let Some(target) = dest.values(l) else {
                return true;
            };
            if let Some(src) = source(l, op.mnemonic(), mask) {
                return covers(Some(target), self.values(src));
            }
            let effect = crate::writes::<HuC6280>(facts, &l);
            if effect.possible {
                return false;
            }
            if !effect.exact {
                return covers(Some(target), self.values(l));
            }
            // One local expression under each required valuation. If a
            // value cannot be established, only unknown could cover it.
            values
                .cases(|read| HuC6280::constant(op, at, &l, read))
                .is_some_and(|results| {
                    results.into_iter().all(|n| {
                        n.and_then(|b| u8::try_from(b).ok())
                            .is_some_and(|b| target.binary_search(&b).is_ok())
                    })
                })
        })
    }
}

// Adapt the checked byte domains to the register-independent local
// operand and constant expressions. No propagated register state is read.
struct Inputs([Option<Vec<u32>>; 12]);

impl Inputs {
    fn read(&self, l: &Location) -> Option<&[u32]> {
        self.0[CELLS.iter().position(|v| v == l)?].as_deref()
    }

    fn cases<T>(&self, eval: impl Fn(&dyn Fn(&Location) -> Option<u32>) -> T) -> Option<Vec<T>> {
        choices::cases(&CELLS, |i| self.0[i].as_deref(), eval)
    }
}

impl PreparedImage<'_, HuC6280> {
    /// Verify proposed incoming states against fresh, independent inputs.
    /// Reconstruct the structural graph from the typed inventory, require
    /// entry coverage and closure along every internal edge, then check
    /// every candidate fetch and all scalar or whole-transfer events.
    /// A wider claim must pass the same permissions on every alternative.
    /// No register worklist or cached access report supplies the answers.
    ///
    /// External exits, devices, other bus mirrors and asynchronous effects
    /// retain the caller obligations of [Self::verify_pages].
    #[doc = concat!("\n# A hand-written arrival table\n\n```rust\n", include_str!("../../../../../examples/checked_page_certificate.rs"), "\n```")]
    pub fn check_page_certificate(
        &self,
        entry: AnalysisPoint,
        registers: &[(RegisterLocation, u8)],
        pages: PageMap,
        logical: &Policy<'_>,
        bus: &Policy<'_>,
        certificate: &PageCertificate,
    ) -> Result<(), PageCertificateError> {
        let inventory = self
            .map_inventory(&pages.windows(0), logical)
            .map_err(PageImageError::from)?;
        let graph = FlowGraph::<HuC6280>::propagate(self.code, entry)
            .map_err(|e| PageImageError::Image(ImageError::Analysis(AnalysisError::Flow(e))))?;
        let items = graph.facts().instructions();
        let states = &certificate.states;
        if items.len() != states.len() {
            return Err(CertificateError::PointCount {
                expected: items.len(),
                actual: states.len(),
            });
        }
        let input = |i| graph.input_index(i).expect("graph point");
        for (i, claim) in states.iter().enumerate() {
            claim.validate(input(i))?;
        }
        states[0].contains_entry(registers, pages)?;
        for (i, item) in items.iter().enumerate() {
            let op = &self.code[input(i)].1;
            HuC6280::form(op).map_err(|_| {
                PageImageError::Image(ImageError::Analysis(AnalysisError::Encoding(input(i))))
            })?;
            let values = states[i].wide();
            for &j in graph.successors(i).expect("graph point") {
                if !states[i].closed_to(&states[j], op, &item.point, &item.semantics, &values) {
                    return Err(CertificateError::MissingSuccessor {
                        input: input(i),
                        successor: input(j),
                    });
                }
            }
        }
        for (i, item) in items.iter().enumerate() {
            inventory.check_claim(input(i), &states[i].wide(), &item.semantics, pages, bus)?;
        }
        Ok(())
    }
}

impl MappedImage<'_, HuC6280> {
    fn check_claim(
        &self,
        input: usize,
        values: &Inputs,
        facts: &ProfileSemantics<HuC6280>,
        pages: PageMap,
        bus: &Policy<'_>,
    ) -> Result<(), PageImageError> {
        let read = |l: &Location| values.read(l);
        self.check_fetch(input, pages, read)?;
        let op = &self.image.code[input].1;
        if transfer::is_transfer(op) {
            return self.check_transfer(input, op, read, bus, |_| Ok(()));
        }
        let alternatives = values
            .cases(|binding| hudson::scalar(&facts.location_accesses, binding))
            .ok_or(Violation::Missing { input })?;
        for operands in alternatives {
            self.check_scalar(input, &operands, read, bus, |_| Ok(()))?;
        }
        Ok(())
    }
}
