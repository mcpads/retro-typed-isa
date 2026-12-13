//! Check both write ranges and the physical footprint of each data access.
use super::*;
use std::collections::{HashMap, HashSet};
use typed_isa_core::{AccessOccurrence, ReferenceKind};

impl<S: CallProfile> Hook<'_, S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    pub(super) fn check_windows<K: Hash + Eq>(
        &self,
        plan: &Plan<'_, S>,
        options: &Options<'_, S>,
        reserved: &[S::Location],
        key: impl Fn(&S::CodeLocation) -> K,
        reference_bytes: impl Fn(&S::Reference) -> Option<Vec<S::CodeLocation>>,
    ) -> Result<Vec<DataAccess<S::CodeLocation>>, Error> {
        let mut occupied = HashMap::new();
        for (start, count) in [
            (&self.entry, self.original.len()),
            (&self.trampoline, plan.displaced_free.len()),
        ] {
            for off in 0..count {
                let p = S::advance(start, off).ok_or(Error::Placement)?;
                if occupied
                    .insert(key(&p.code_location()), occupied.len())
                    .is_some()
                {
                    return Err(Error::Overlap);
                }
            }
        }
        let lookup = |loc: &S::CodeLocation| occupied.get(&key(loc)).copied();
        if lookup(&plan.resume.code_location()).is_some()
            || self
                .entries
                .iter()
                .any(|p| p != &self.entry && lookup(&p.code_location()).is_some())
        {
            return Err(Error::Overlap);
        }
        // The caller still owns full retained extents. Protect every byte
        // we can name, even when the data and code mappings use mirrors.
        let mut code = HashSet::from([key(&plan.resume.code_location())]);
        code.extend(self.entries.iter().map(|p| key(&p.code_location())));
        let mut stack = HashSet::new();
        if let Some(m) = &options.memory {
            stack.extend(m.stack.iter().map(&key));
            if stack.len() < plan.stack_peak || stack.len() != m.stack.len() {
                return Err(Error::Overlap);
            }
        }
        let reserved_byte = |a: &S::CodeLocation| lookup(a).is_some() || stack.contains(&key(a));
        if let Some(bytes) = options.preceding {
            let (base, facts) = S::check_preceding(&self.entry, bytes)?;
            for i in 0..bytes.len() {
                let loc = S::advance(&base, i).ok_or(Error::Boundary)?.code_location();
                if lookup(&loc).is_some() {
                    return Err(Error::Overlap);
                }
                code.insert(key(&loc));
            }
            for r in facts.static_references {
                let addresses = reference_bytes(&r.target).ok_or(Error::Overlap)?;
                if !S::mapping_matches(&r.target, &addresses, options.bindings)
                    || addresses.iter().any(reserved_byte)
                {
                    return Err(Error::Overlap);
                }
            }
        }
        for (index, seq) in self.retained.iter().enumerate() {
            checked_replacement::check_incoming::<S>(seq, index, &self.entry, &lookup)?;
            code.extend(
                seq.instructions()
                    .iter()
                    .map(|i| key(&i.point.code_location())),
            );
            for edge in seq.edges() {
                code.insert(key(&edge.target.code_location()));
                if edge.target == self.entry
                    && S::pending_edge(&seq.instructions()[edge.source].semantics)
                {
                    return Err(Error::Boundary);
                }
            }
            for (_, r) in seq.static_references() {
                if reference_bytes(&r.target)
                    .ok_or(Error::Overlap)?
                    .iter()
                    .any(reserved_byte)
                {
                    return Err(Error::Overlap);
                }
            }
        }

        let mut reads = HashSet::new();
        let mut writes = HashSet::new();
        let known_code = |a: &S::CodeLocation| lookup(a).is_some() || code.contains(&key(a));
        if let Some(memory) = &options.memory {
            reads.extend(memory.read.iter().map(&key));
            writes.extend(memory.write.iter().map(&key));
            if memory.stack.iter().any(known_code) {
                return Err(Error::Overlap);
            }
        }
        let mut accesses = Vec::new();
        for (index, span) in S::instructions(&plan.body).iter().enumerate() {
            let p = S::advance(&self.trampoline, span.offset).ok_or(Error::Placement)?;
            let f = S::semantics(&span.instruction, &p).map_err(|_| Error::Placement)?;
            for (b, (reg, _)) in options.bindings.iter().enumerate() {
                if f.location_accesses.iter().any(|a| {
                    a.kind == AccessKind::Write
                        && !S::memory(&a.location)
                        && S::storage_relation(reg, &a.location) != StorageRelation::Disjoint
                }) {
                    return Err(Error::Binding(b));
                }
            }
            if !plain::<S>(&f) || S::stack(&span.instruction, &p).is_some() {
                continue;
            }
            if reserved
                .iter()
                .any(|r| f.may_read::<S>(r) || f.may_write::<S>(r))
                || (S::link_register().is_some()
                    && f.location_accesses.iter().any(|a| S::scratch(&a.location)))
            {
                return Err(Error::Link);
            }
            // Require a one-to-one match of direct references and memory
            // accesses. Neither a partial projection nor an empty one suffices.
            let mut memory = f
                .location_accesses
                .iter()
                .filter(|a| S::memory(&a.location));
            let fail = || Error::Memory(index);
            let mut references = f.static_references;
            if references.is_empty() {
                for effect in memory.clone() {
                    let target =
                        S::bound_reference(&effect.location, options.bindings).ok_or_else(fail)?;
                    references.push(typed_isa_core::StaticReference {
                        target,
                        kind: match effect.kind {
                            AccessKind::Read => ReferenceKind::Read,
                            AccessKind::Write => ReferenceKind::Write,
                        },
                        occurrence: effect.occurrence,
                    });
                }
            }
            for r in &references {
                let addresses = reference_bytes(&r.target).ok_or_else(fail)?;
                if r.occurrence != AccessOccurrence::Always
                    || !S::mapping_matches(&r.target, &addresses, options.bindings)
                {
                    return Err(fail());
                }
                if addresses.iter().any(|a| {
                    reserved_byte(a) || (r.kind != ReferenceKind::Address && code.contains(&key(a)))
                }) {
                    return Err(Error::Overlap);
                }
                let (kind, allowed) = match r.kind {
                    ReferenceKind::Address => continue,
                    ReferenceKind::Read => (AccessKind::Read, &reads),
                    ReferenceKind::Write => (AccessKind::Write, &writes),
                };
                let effect = memory.next().ok_or_else(fail)?;
                if effect.kind != kind
                    || effect.occurrence != AccessOccurrence::Always
                    || addresses.iter().any(|a| !allowed.contains(&key(a)))
                    || addresses.iter().map(&key).collect::<HashSet<_>>().len() != addresses.len()
                {
                    return Err(fail());
                }
                accesses.push(DataAccess {
                    instruction: index,
                    kind,
                    addresses,
                });
            }
            if memory.next().is_some() {
                return Err(fail());
            }
        }
        Ok(accesses)
    }
}
