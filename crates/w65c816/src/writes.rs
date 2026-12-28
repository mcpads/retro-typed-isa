use expected_write::{ExpectedWrite, TypedSource, TypedSources, WritePlanError, WriteSite};

use crate::{
    AssembledProgram, CodeLocation, W65C816M8X8, W65C816M8X16, W65C816M16X8, W65C816M16X16,
    WidthState,
};

#[cfg(kani)]
mod proofs;

fn width_runs(modes: &[crate::CpuMode]) -> impl Iterator<Item = &[crate::CpuMode]> {
    modes.chunk_by(|a, b| a.widths() == b.widths())
}

fn original_run(original: &[u8], start: usize, end: usize) -> &[u8] {
    &original[start.min(original.len())..end.min(original.len())]
}

/// Bind all the instructions in a code-only program to one machine-code region.
///
/// Available with the `expected-write` feature. Each maximal run of equal
/// incoming M/X widths produces one write. The run's hexadecimal byte offset
/// is appended to both IDs, e.g. `routine+0` and `routine+a`. A failed bind
/// leaves the registry unchanged.
///
/// Supply the original bytes covering the site's overlap with the input image.
/// The caller maps each instruction location and byte index to a file offset,
/// declares the region and adds every returned write to the same plan. The
/// plan checks the actual overlap, original bytes and final output. The caller
/// remains responsible for runtime mode and bank selection.
pub fn bind_program_writes(
    sources: &mut TypedSources,
    region_id: &str,
    site: WriteSite<'_>,
    source_id: &str,
    program: &AssembledProgram,
    image_offset: impl Fn(&CodeLocation, usize) -> Option<usize>,
) -> Result<Vec<ExpectedWrite>, WritePlanError> {
    for (label, value) in [("write id", site.id), ("assembly source id", source_id)] {
        if value.trim().is_empty() {
            return Err(WritePlanError::EmptyText { label });
        }
    }
    let bytes = program.bytes();
    let original = site.expected_original;
    if original.len() > bytes.len() {
        return Err(WritePlanError::OriginalLengthMismatch {
            write_id: site.id.into(),
            expected: bytes.len(),
            actual: original.len(),
        });
    }
    site.offset
        .checked_add(bytes.len())
        .ok_or_else(|| WritePlanError::WriteRangeOverflow {
            write_id: site.id.into(),
        })?;
    let reject = |message| WritePlanError::MachineCodeVerification {
        write_id: site.id.into(),
        stage: "bind W65C816 program",
        message,
    };
    let gap = || reject("expected a nonempty program containing only instructions".into());
    let mut staged = TypedSources::new();
    let mut writes = Vec::new();
    let mut spans = program.instruction_spans();
    let mut cursor = 0;
    for run in width_runs(program.instruction_modes()) {
        let (group, rest) = spans.split_at_checked(run.len()).ok_or_else(gap)?;
        spans = rest;
        if group[0].offset != cursor {
            return Err(gap());
        }
        let last = &group[group.len() - 1];
        let end = last.offset + last.bytes.len().get();
        let id = format!("{}+{cursor:x}", site.id);
        let run_id = format!("{source_id}+{cursor:x}");
        let run_site = WriteSite {
            id: &id,
            offset: site.offset + cursor,
            expected_original: original_run(original, cursor, end),
            ..site
        };
        macro_rules! bind {
            ($profile:ty) => {
                staged.bind(
                    region_id,
                    run_site,
                    &run_id,
                    TypedSource::<$profile>::from_run(bytes, group)
                        .map_err(|e| reject(e.to_string()))?,
                    &image_offset,
                )?
            };
        }
        writes.push(match run[0].widths() {
            WidthState::M8_X8 => bind!(W65C816M8X8),
            WidthState::M8_X16 => bind!(W65C816M8X16),
            WidthState::M16_X8 => bind!(W65C816M16X8),
            WidthState::M16_X16 => bind!(W65C816M16X16),
        });
        cursor = end;
    }
    if cursor == 0 || cursor != bytes.len() || !spans.is_empty() {
        return Err(gap());
    }
    sources.try_extend(staged)?;
    Ok(writes)
}
