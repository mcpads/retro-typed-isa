//! Validation of explicitly declared straight-line mode-normalizing entries.

use typed_isa_core::{
    ControlAction, EntryModeError, EntryModeFailure, EntryModes, ResolvedLabel, StaticSemantics,
};

use super::{AssemblerError, CpuMode, InstructionSpan, decode_bytes};
use crate::{AnalysisPoint, CodeLocation, Instruction, InstructionSemantics, Width};

#[derive(Debug, Clone)]
pub(super) struct EntryModeDeclaration {
    pub entry: String,
    pub modes: Vec<CpuMode>,
    pub settled: String,
}

pub(super) fn validate_entry_modes(
    declarations: &[EntryModeDeclaration],
    labels: &[ResolvedLabel<CodeLocation>],
    spans: &[InstructionSpan],
    modes: &[CpuMode],
) -> Result<Vec<EntryModes<CodeLocation, CpuMode>>, AssemblerError> {
    let label_location = |name: &str| {
        labels
            .binary_search_by(|label| label.name.as_str().cmp(name))
            .map(|index| labels[index].location)
            .map_err(|_| AssemblerError::UndefinedLabel(name.to_owned()))
    };
    let mut entries = std::collections::BTreeMap::new();
    for declaration in declarations {
        let entry = label_location(&declaration.entry)?;
        let settled = label_location(&declaration.settled)?;
        let failure = |at, reason| error(entry, at, None, reason);
        if entries.contains_key(&entry.to_u32()) {
            return Err(failure(entry, EntryModeFailure::DuplicateEntry));
        }
        if declaration.modes.is_empty() {
            return Err(failure(entry, EntryModeFailure::EmptyModes));
        }
        let instruction_index = |location: CodeLocation| {
            spans
                .binary_search_by_key(&location.to_u32(), |span| span.location.to_u32())
                .map_err(|_| failure(location, EntryModeFailure::NotInstruction))
        };
        let start = instruction_index(entry)?;
        let end = instruction_index(settled)?;
        if end < start {
            return Err(failure(settled, EntryModeFailure::InvalidRange));
        }
        let mut admitted = Vec::new();
        for &mode in &declaration.modes {
            if !admitted.contains(&mode) {
                admitted.push(mode);
            }
        }
        let result = EntryModes {
            entry,
            settled,
            modes: admitted,
            settled_mode: modes[end],
        };
        for &mode in &result.modes {
            validate_prologue(&result, mode, &spans[start..end], &modes[start..end])?;
        }
        entries.insert(entry.to_u32(), result);
    }
    Ok(entries.into_values().collect())
}

fn error(
    entry: CodeLocation,
    at: CodeLocation,
    mode: Option<CpuMode>,
    failure: EntryModeFailure<CpuMode>,
) -> AssemblerError {
    AssemblerError::EntryMode(Box::new(EntryModeError {
        entry,
        at,
        mode,
        failure,
    }))
}

fn validate_prologue(
    entry: &EntryModes<CodeLocation, CpuMode>,
    initial: CpuMode,
    spans: &[InstructionSpan],
    declared_modes: &[CpuMode],
) -> Result<(), AssemblerError> {
    let failure = |at, reason| error(entry.entry, at, Some(initial), reason);
    let mut actual = initial;
    let mut at = entry.entry;
    for (span, &declared) in spans.iter().zip(declared_modes) {
        if span.location != at {
            return Err(failure(at, EntryModeFailure::NotInstruction));
        }
        let decoded = decode_bytes(span.bytes.as_slice(), actual.widths())
            .map_err(|_| failure(at, EntryModeFailure::EncodingMismatch))?;
        if decoded.instruction != span.instruction || decoded.len != span.bytes.len().get() {
            return Err(failure(at, EntryModeFailure::EncodingMismatch));
        }
        let expected = semantics_at(&span.instruction, at, declared)
            .map_err(|_| failure(at, EntryModeFailure::UnavailableState))?;
        let observed = semantics_at(&span.instruction, at, actual)
            .map_err(|_| failure(at, EntryModeFailure::UnavailableState))?;
        if !matches!(expected.control_flow.action, ControlAction::Continue)
            || !matches!(observed.control_flow.action, ControlAction::Continue)
            || observed.control_flow.delay_slot.is_some()
        {
            return Err(failure(at, EntryModeFailure::UnsupportedControl));
        }
        let next = observed
            .control_flow
            .fallthrough
            .ok_or_else(|| failure(at, EntryModeFailure::UnsupportedControl))?;
        let next_mode = next
            .mode()
            .ok_or_else(|| failure(at, EntryModeFailure::UnavailableState))?;
        if expected.location_accesses != observed.location_accesses
            || expected.static_references != observed.static_references
        {
            return Err(failure(at, EntryModeFailure::EffectsMismatch));
        }
        // Assumptions select lowering; only the semantic successor changes actual state.
        actual = next_mode;
        at = next.location();
    }
    if at != entry.settled {
        return Err(failure(at, EntryModeFailure::NotInstruction));
    }
    if actual != entry.settled_mode {
        return Err(failure(
            at,
            EntryModeFailure::StateMismatch {
                arrival: actual,
                required: entry.settled_mode,
            },
        ));
    }
    Ok(())
}

fn semantics_at(
    instruction: &Instruction,
    location: CodeLocation,
    mode: CpuMode,
) -> Result<InstructionSemantics, crate::SemanticError> {
    let point = AnalysisPoint::new(location, mode);
    match (mode.widths().accumulator, mode.widths().index) {
        (Width::Eight, Width::Eight) => crate::W65C816M8X8::semantics(instruction, &point),
        (Width::Eight, Width::Sixteen) => crate::W65C816M8X16::semantics(instruction, &point),
        (Width::Sixteen, Width::Eight) => crate::W65C816M16X8::semantics(instruction, &point),
        (Width::Sixteen, Width::Sixteen) => crate::W65C816M16X16::semantics(instruction, &point),
    }
}
