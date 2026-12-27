//! Check a fixed-size, single-entry inline replacement before planning a write.
//!
//! Strictly decode a caller-declared original code range and verify a checked
//! assembler's candidate under the same profile. Both must fall through with
//! the supplied context. Retained code inventories and additional entries
//! bound the incoming-edge and reference checks. The consumer supplies the
//! memory map, protected locations and exact code boundaries.
//!
//! This policy does not infer liveness, discover code, resolve runtime memory
//! accesses, or establish value equivalence. Use a separate final-write plan
//! to verify the immutable input, output ownership and produced bytes.

#![deny(missing_docs)]

mod error;
#[cfg(kani)]
mod proofs;

use std::{collections::HashMap, hash::Hash};

use typed_isa_core::{
    AccessKind, ControlAction, ControlBoundary, ControlTarget, EdgeKind, InstructionSpan,
    LocatedPoint, ProfileSequence, SequenceEdge, StaticReference, StaticSemantics,
};

pub use error::{CheckError, Inventory};

/// Inputs for one straight-line patch site. Use one exact profile throughout.
pub struct InlineReplacement<'a, 'review, S: StaticSemantics> {
    /// Full original instructions taken from the verified immutable input.
    pub original: &'a [u8],
    /// All output bytes of the checked replacement assembly.
    pub replacement: &'a [u8],
    /// The same assembly's executable instruction spans, in emission order.
    pub spans: &'review [InstructionSpan<S::CodeLocation, S::Instruction>],
    /// Storage the replacement must never write, including partial aliases.
    pub protected: &'review [S::Location],
    /// Independently established entry points, such as exported labels.
    pub entries: &'review [S::AnalysisPoint],
    /// Other declared instruction inventories whose edges and references must
    /// be checked. Verify their entire byte extents are outside the site before
    /// passing them here. Sequences contain starts and facts only. An empty
    /// slice makes no claim about callers elsewhere in the image.
    pub retained: &'review [&'review ProfileSequence<S>],
}

/// The exact byte slices that passed the checks and their derived facts.
#[derive(Debug)]
pub struct CheckedReplacement<'a, S: StaticSemantics> {
    original: &'a [u8],
    replacement: &'a [u8],
    before: ProfileSequence<S>,
    after: ProfileSequence<S>,
}

impl<'a, S: StaticSemantics> CheckedReplacement<'a, S> {
    /// Original bytes to require in the final write plan.
    pub fn original(&self) -> &'a [u8] {
        self.original
    }

    /// Validated bytes to give the final write plan.
    pub fn replacement(&self) -> &'a [u8] {
        self.replacement
    }

    /// Original facts, indexed by source instruction.
    pub fn original_analysis(&self) -> &ProfileSequence<S> {
        &self.before
    }

    /// Candidate facts, indexed by replacement instruction.
    pub fn replacement_analysis(&self) -> &ProfileSequence<S> {
        &self.after
    }
}

impl<'a, S> InlineReplacement<'a, '_, S>
where
    S: StaticSemantics,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    /// Verify the site before creating a write. The mapping functions must be
    /// stable throughout the check and independent of the proposed bytes.
    ///
    /// * `point_at` maps each byte offset, including the one-past resume point,
    ///   to its architectural address and required context. Return `None` on
    ///   overflow. Only instruction starts and the resume point require a
    ///   valid execution context.
    /// * `key` maps code addresses to byte identities, including any mirrors.
    ///   Distinct address spaces must have distinct identities.
    /// * `reference_bytes` maps a complete reference to every addressed byte
    ///   in code space. Use `Some(vec![])` only for a proven separate space
    ///   and `None` for an unresolved mapping. Unresolved mappings fail.
    ///
    /// Static references must preserve target, width, direction, occurrence,
    /// order and multiplicity. No retained or replacement reference may touch
    /// the site. An incoming edge may reach only its exact first point.
    pub fn check<K: Eq + Hash>(
        self,
        point_at: impl Fn(usize) -> Option<S::AnalysisPoint>,
        key: impl Fn(&S::CodeLocation) -> K,
        reference_bytes: impl Fn(&S::Reference) -> Option<Vec<S::CodeLocation>>,
    ) -> Result<CheckedReplacement<'a, S>, CheckError> {
        let len = self.original.len();
        if len == 0 || len != self.replacement.len() {
            return Err(CheckError::Extent {
                original: len,
                replacement: self.replacement.len(),
            });
        }
        let mut points = Vec::with_capacity(len + 1);
        let mut offsets = HashMap::with_capacity(len);
        for offset in 0..=len {
            let point = point_at(offset).ok_or(CheckError::Placement { offset })?;
            let address = key(&point.code_location());
            if offsets.contains_key(&address) {
                return Err(CheckError::Placement { offset });
            }
            if offset < len {
                offsets.insert(address, offset);
            }
            points.push(point);
        }
        let before = analyze::<S>(self.original, &points, None)?;
        let after = analyze::<S>(self.replacement, &points, Some(self.spans))?;

        for (instruction, access) in after.location_accesses() {
            if let Some(protected) = self
                .protected
                .iter()
                .position(|location| access.may_access::<S>(AccessKind::Write, location))
            {
                return Err(CheckError::Clobber {
                    instruction,
                    protected,
                });
            }
        }
        if !unchanged_references(before.static_references(), after.static_references()) {
            return Err(CheckError::ChangedReferences);
        }

        let lookup = |address: &S::CodeLocation| offsets.get(&key(address)).copied();
        let check_refs = |code: &ProfileSequence<S>, inventory| {
            for (instruction, reference) in code.static_references() {
                let addresses =
                    reference_bytes(&reference.target).ok_or(CheckError::UnmappedReference {
                        inventory,
                        instruction,
                    })?;
                if let Some(offset) = addresses.iter().find_map(&lookup) {
                    return Err(CheckError::ReferenceOverlap {
                        inventory,
                        instruction,
                        offset,
                    });
                }
            }
            Ok(())
        };
        check_refs(&after, Inventory::Replacement)?;
        for (index, entry) in self.entries.iter().enumerate() {
            if let Some(offset) = lookup(&entry.code_location())
                && entry != &points[0]
            {
                return Err(CheckError::Entry { index, offset });
            }
        }
        for (index, code) in self.retained.iter().enumerate() {
            check_incoming::<S>(code, index, &points[0], &lookup)?;
            check_refs(code, Inventory::Retained(index))?;
        }
        Ok(CheckedReplacement {
            original: self.original,
            replacement: self.replacement,
            before,
            after,
        })
    }
}

// Replacement instructions may have different indices and widths. Their
// flattened sequence of complete references must still agree in order.
fn unchanged_references<'a, R: PartialEq + 'a>(
    before: impl Iterator<Item = (usize, &'a StaticReference<R>)>,
    after: impl Iterator<Item = (usize, &'a StaticReference<R>)>,
) -> bool {
    before.map(|(_, r)| r).eq(after.map(|(_, r)| r))
}

fn analyze<S>(
    bytes: &[u8],
    points: &[S::AnalysisPoint],
    spans: Option<&[InstructionSpan<S::CodeLocation, S::Instruction>]>,
) -> Result<ProfileSequence<S>, CheckError>
where
    S: StaticSemantics,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    let inventory = if spans.is_some() {
        Inventory::Replacement
    } else {
        Inventory::Original
    };
    let mut instructions = Vec::new();
    let mut offset = 0;
    while offset < bytes.len() {
        let location = points[offset].code_location();
        let decoded =
            S::decode_one(&bytes[offset..], &location).map_err(|source| CheckError::Decode {
                inventory,
                offset,
                source: Box::new(source),
            })?;
        let end = offset + decoded.source().len().get();
        if bytes.get(offset..end) != Some(decoded.source().as_slice())
            || S::encode_one(decoded.instruction(), &location)
                .as_ref()
                .ok()
                != Some(decoded.source())
        {
            return Err(CheckError::Encoding { inventory, offset });
        }
        if let Some(spans) = spans {
            let span = spans
                .get(instructions.len())
                .ok_or(CheckError::Span { offset })?;
            if span.offset != offset
                || span.location != location
                || &span.bytes != decoded.source()
                || &span.instruction != decoded.instruction()
            {
                return Err(CheckError::Span { offset });
            }
        }
        instructions.push((offset, decoded.into_instruction()));
        offset = end;
    }
    if spans.is_some_and(|spans| spans.len() != instructions.len()) {
        return Err(CheckError::Span { offset });
    }
    let analysis = S::analyze_sequence(
        instructions
            .iter()
            .map(|(offset, instruction)| (points[*offset].clone(), instruction)),
    )
    .map_err(|source| CheckError::Semantics {
        inventory,
        source: Box::new(source),
    })?;
    for (index, item) in analysis.instructions().iter().enumerate() {
        let flow = &item.semantics.control_flow;
        let offset = instructions[index].0;
        if !matches!(flow.action, ControlAction::Continue) || flow.delay_slot.is_some() {
            return Err(CheckError::Control { inventory, offset });
        }
        let next_offset = instructions
            .get(index + 1)
            .map_or(bytes.len(), |(next, _)| *next);
        if flow.fallthrough.as_ref() != Some(&points[next_offset])
            || S::invalidates_fallthrough_profile(&item.semantics.location_accesses)
        {
            return Err(CheckError::Successor { inventory, offset });
        }
    }
    Ok(analysis)
}

// An edge can be external to the retained inventory and still hit a patch.
// Only fallthrough inherits the source's profile invalidation rule.
fn permits_edge<P: Eq>(
    entry: &P,
    offset: usize,
    edge: &SequenceEdge<P>,
    delayed: bool,
    invalidates: impl FnOnce() -> bool,
) -> bool {
    offset == 0
        && edge.target == *entry
        && !delayed
        && !matches!(edge.kind, EdgeKind::DelaySlot(_))
        && (edge.kind != EdgeKind::Fallthrough || !invalidates())
}

/// Check retained starts and control edges against a byte-offset lookup.
/// Only an exact entry at offset zero is permitted.
/// Check full instruction extents and data references
/// separately, since this inventory only identifies instruction starts.
pub fn check_incoming<S>(
    code: &ProfileSequence<S>,
    index: usize,
    entry: &S::AnalysisPoint,
    lookup: impl Fn(&S::CodeLocation) -> Option<usize>,
) -> Result<(), CheckError>
where
    S: StaticSemantics,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    for (instruction, item) in code.instructions().iter().enumerate() {
        if let Some(offset) = lookup(&item.point.code_location()) {
            return Err(CheckError::RetainedOverlap {
                index,
                instruction,
                offset,
            });
        }
    }
    // External means absent from this inventory. The point can still land
    // inside the replacement, including an operand with no instruction start.
    for edge in code.edges() {
        let Some(offset) = lookup(&edge.target.code_location()) else {
            continue;
        };
        let source = &code.instructions()[edge.source].semantics;
        if !permits_edge(
            entry,
            offset,
            edge,
            source.control_flow.delay_slot.is_some(),
            || S::invalidates_fallthrough_profile(&source.location_accesses),
        ) {
            return Err(CheckError::Incoming {
                index,
                instruction: edge.source,
                kind: edge.kind,
                offset,
            });
        }
    }
    for (instruction, flow) in code.control_boundaries() {
        if flow.action.direct_transfer().is_some() {
            continue;
        }
        match &flow.action {
            ControlAction::Boundary(
                ControlBoundary::Trap {
                    target: Some(ControlTarget::Direct(_)),
                    ..
                }
                | ControlBoundary::Wait { .. }
                | ControlBoundary::Stop { .. },
            ) => {}
            _ => return Err(CheckError::UnresolvedControl { index, instruction }),
        }
    }
    Ok(())
}
