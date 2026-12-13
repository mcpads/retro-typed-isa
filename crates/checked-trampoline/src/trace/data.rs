//! Cross-check logical RAM observations against the checked address grants.
use super::*;
use std::collections::{HashMap, HashSet};

/// One completed logical data operation in architectural address order.
/// Exclude instruction fetches, stack operations and device bus cycles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataEvent<C> {
    /// Executing instruction address, before any transfer.
    pub pc: C,
    /// Read or write.
    pub kind: AccessKind,
    /// Complete ordered list of architectural addresses.
    pub addresses: Vec<C>,
    /// One observed byte per address.
    pub bytes: Vec<u8>,
}

/// A complete recording including non-stack data observations.
pub struct Recording<'a, S: TraceProfile> {
    /// One sample before each instruction, plus resume.
    pub samples: &'a [Sample<S>],
    /// Every logical data access in execution order, excluding the stack.
    pub data: &'a [DataEvent<S::CodeLocation>],
}

impl<S: TraceProfile> Hook<'_, S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    pub(super) fn verify_data<K: Eq + Hash>(
        &self,
        plan: &Plan<'_, S>,
        options: &Options<'_, S>,
        key: impl Fn(&S::CodeLocation) -> K,
        original: &Recording<'_, S>,
        hooked: &Recording<'_, S>,
    ) -> Result<(), Mismatch> {
        if let Some(memory) = &options.memory {
            let grants: HashSet<_> = memory.stack.iter().map(&key).collect();
            let mut active = HashSet::new();
            for depth in 0..plan.stack_peak {
                let fail = || {
                    Mismatch::Sample(
                        Run::Hooked,
                        0,
                        format!("unavailable stack byte at depth {depth}"),
                    )
                };
                let address = S::stack_byte(&hooked.samples[0], depth).ok_or_else(fail)?;
                let k = key(&address);
                if !grants.contains(&k) || !active.insert(k) {
                    return Err(fail());
                }
            }
        }
        let mut input_index = 0;
        // Repeated reads from ordinary RAM must agree until a write.
        let mut ram = HashMap::new();
        let body = S::instructions(&plan.body);
        for (event, op) in plan.accesses.iter().enumerate() {
            let i = op.instruction;
            let output =
                hooked.validate(Run::Hooked, event, plan.continuation + i, &body[i], op)?;
            if let Some(j) = i.checked_sub(self.payload.len()) {
                let input =
                    original.validate(Run::Original, input_index, j, &plan.displaced[j], op)?;
                if input != output {
                    return Err(Mismatch::Memory(
                        Run::Hooked,
                        event,
                        format!("replay differs from original event {input_index}"),
                    ));
                }
                input_index += 1;
            }
            for (address, &byte) in op.addresses.iter().zip(output) {
                if let Some(previous) = ram.insert(key(address), byte)
                    && op.kind == AccessKind::Read
                    && previous != byte
                {
                    return Err(Mismatch::Memory(
                        Run::Hooked,
                        event,
                        format!("read changed at {address:?} without a write"),
                    ));
                }
            }
        }
        for (run, actual, expected) in [
            (Run::Original, original.data.len(), input_index),
            (Run::Hooked, hooked.data.len(), plan.accesses.len()),
        ] {
            if actual != expected {
                return Err(Mismatch::Memory(
                    run,
                    expected,
                    format!("expected {expected} events, got {actual}"),
                ));
            }
        }
        Ok(())
    }
}

impl<S: TraceProfile> Recording<'_, S> {
    fn validate(
        &self,
        run: Run,
        event_index: usize,
        sample_index: usize,
        span: &Span<S>,
        op: &DataAccess<S::CodeLocation>,
    ) -> Result<&[u8], Mismatch> {
        let fail = |reason: &str| {
            Mismatch::Memory(
                run,
                event_index,
                format!("{reason} at sample {sample_index}"),
            )
        };
        let event = self
            .data
            .get(event_index)
            .ok_or_else(|| fail("missing access"))?;
        if event.pc != span.location {
            return Err(fail(&format!(
                "expected PC {:?}, got {:?}",
                span.location, event.pc
            )));
        }
        if event.kind != op.kind || event.addresses != op.addresses {
            return Err(fail(&format!(
                "expected {:?} at {:?}, got {:?} at {:?}",
                op.kind, op.addresses, event.kind, event.addresses
            )));
        }
        if event.bytes.len() != event.addresses.len()
            || !S::data_matches(
                &span.instruction,
                &self.samples[sample_index].registers,
                &self.samples[sample_index + 1].registers,
                &event.bytes,
            )
        {
            return Err(fail("data bytes disagree with width or register"));
        }
        Ok(&event.bytes)
    }
}
