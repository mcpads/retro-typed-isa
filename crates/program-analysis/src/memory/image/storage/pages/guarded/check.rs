//! Local obligations for an untrusted invariant. Every candidate row is
//! checked, including any additional rows on an otherwise unused arm.
use super::super::{PageCertificateError, certificate::source};
use super::{
    CELLS, Graph, Guard, GuardedPageCertificate, GuardedPageState, HuC6280, Instruction,
    PageImageError, PageMap, Policy, PreparedImage, RegisterLocation, Values, cell, entry_values,
    value,
};
use crate::{RegisterProfile, memory::CertificateError};
use ::huc6280::{AnalysisPoint, Operand};
use std::collections::BTreeSet;
use typed_isa_core::ProfileSemantics;

type Claims = BTreeSet<GuardedPageState>;

pub(super) fn covers(offer: &GuardedPageState, required: &GuardedPageState) -> bool {
    offer.flags == required.flags
        && offer
            .values
            .iter()
            .zip(&required.values)
            .all(|(x, y)| x.is_none() || x == y)
}

// One and the same row must cover every cell, including any unknown
// input. A union of projections cannot establish this obligation.
fn covered(claims: &Claims, required: GuardedPageState) -> bool {
    if claims.contains(&required) {
        return true;
    }
    let lo = GuardedPageState {
        values: [None; 12],
        ..required
    };
    let hi = GuardedPageState {
        values: [Some(u8::MAX); 12],
        ..required
    };
    claims.range(lo..=hi).any(|row| covers(row, &required))
}

// Derive the local postcondition cell by cell. Page-register transfers
// are checked against the selected sources in the original assignment.
fn post(
    values: &Values,
    op: &Instruction,
    at: &AnalysisPoint,
    facts: &ProfileSemantics<HuC6280>,
) -> Values {
    let mask = if let Operand::Byte(n) = op.operand() {
        n
    } else {
        0
    };
    CELLS.map(|l| {
        if let Some(from) = source(l, op.mnemonic(), mask) {
            return values[cell(&from)?];
        }
        let effect = crate::writes::<HuC6280>(facts, &l);
        if effect.possible {
            None
        } else if effect.exact {
            HuC6280::constant(op, at, &l, |r| value(values, r)).and_then(|n| u8::try_from(n).ok())
        } else {
            values[cell(&l)?]
        }
    })
}

fn check_edges(
    graph: &Graph,
    code: &[(u16, Instruction)],
    table: &[Claims],
) -> Result<(), PageCertificateError> {
    let items = graph.facts().instructions();
    for (index, item) in items.iter().enumerate() {
        let input = graph.input_index(index).expect("graph instruction");
        let op = &code[input].1;
        let facts = &item.semantics;
        let flow = &facts.control_flow;
        for row in &table[index] {
            let next =
                HuC6280::next_flags(op, &item.point, facts, row.flags, |l| value(&row.values, l));
            let values = post(&row.values, op, &item.point, facts);
            let taken = HuC6280::taken(op, row.flags);
            for &dest in graph.successors(index).expect("graph instruction") {
                let point = &items[dest].point;
                let sequential = flow.fallthrough.as_ref() == Some(point);
                let direct = flow
                    .action
                    .direct_transfer()
                    .is_some_and(|(p, _)| p == point);
                // A zero displacement may make both roles the same edge.
                if (taken == Some(true) && sequential && !direct)
                    || (taken == Some(false) && direct && !sequential)
                {
                    continue;
                }
                for flags in 0..16 {
                    if next & (1 << flags) != 0
                        && !covered(&table[dest], GuardedPageState { flags, values })
                    {
                        return Err(CertificateError::MissingSuccessor {
                            input,
                            successor: graph.input_index(dest).expect("graph instruction"),
                        });
                    }
                }
            }
        }
    }
    Ok(())
}

impl PreparedImage<'_, HuC6280> {
    /// Check a guarded invariant against the supplied code, entry facts,
    /// mapping and policies. No propagation result is trusted or required.
    ///
    /// The proposal must cover all sixteen initial flag assignments.
    /// For each internal edge and possible output assignment, one row
    /// must cover all twelve resulting cells simultaneously. Every
    /// proposed row must also pass the fetch and data obligations of
    /// [Self::verify_guarded_pages], including rows on unreachable arms.
    /// The solver's widening threshold and report limit do not apply.
    pub fn check_guarded_page_certificate(
        &self,
        entry: AnalysisPoint,
        registers: &[(RegisterLocation, u8)],
        pages: PageMap,
        logical: &Policy<'_>,
        bus: &Policy<'_>,
        certificate: &GuardedPageCertificate,
    ) -> Result<(), PageCertificateError> {
        let inventory = self
            .map_inventory(&pages.windows(0), logical)
            .map_err(PageImageError::from)?;
        let graph = self.page_graph(entry)?;
        let count = graph.facts().instructions().len();
        if certificate.states.len() != count {
            return Err(CertificateError::PointCount {
                expected: count,
                actual: certificate.states.len(),
            });
        }
        let mut table = Vec::with_capacity(count);
        for (index, rows) in certificate.states.iter().enumerate() {
            let mut claims = Claims::new();
            for (state, &row) in rows.iter().enumerate() {
                if row.flags >= 16 || !claims.insert(row) {
                    return Err(CertificateError::InvalidState {
                        input: graph.input_index(index).expect("graph instruction"),
                        state,
                    });
                }
            }
            table.push(claims);
        }
        let values = entry_values(registers, pages)?;
        for flags in 0..16 {
            if !covered(&table[0], GuardedPageState { flags, values }) {
                return Err(CertificateError::MissingEntry);
            }
        }
        check_edges(&graph, self.code, &table)?;
        inventory.check_rows(&graph, certificate, pages, bus, None)?;
        Ok(())
    }
}
