//! Apply exactly the same window validation and split projection as the
//! fixed-image verifier to single-byte accesses in a transfer.
use super::{MappedImage, MemoryProfile, Piece, Policy, StorageError, StorageWindow, Windows};
use crate::memory::block::{
    Block, Event, MappedViolation, Phase, Saved, StorageDependency, Violation,
};
use std::collections::BTreeMap;
use typed_isa_core::AccessKind;

type Byte = (u32, u32);

impl Windows {
    fn byte(&self, event: Event) -> Result<Piece, StorageError> {
        let mut pieces = self
            .project(event.access.bytes)
            .map_err(StorageError::Unmapped)?;
        Ok(pieces.next().expect("a mapped byte has exactly one piece"))
    }
}

// Saves precede every payload write. A restore must see its own save,
// so only subsequent saves can interfere. Payload reads have no exemption.
fn prior_save(saves: &[(Byte, Event)], byte: Byte, reader: Phase) -> Option<Event> {
    let skip = match reader {
        Phase::Restore(Saved::Y) => 1,
        Phase::Restore(Saved::A) => 2,
        Phase::Restore(Saved::X) => 3,
        _ => 0,
    };
    saves
        .iter()
        .skip(skip)
        .find_map(|&(at, event)| (at == byte).then_some(event))
}

fn find(block: Block, windows: &Windows) -> Result<Option<StorageDependency>, StorageError> {
    let mut payload = BTreeMap::new();
    let mut saves = Vec::new();
    let mut first = None;
    for event in block.events() {
        // Require a complete mapping even after finding an early witness.
        let byte = windows.byte(event)?.start();
        if first.is_some() {
            continue;
        }
        match (event.phase, event.access.kind) {
            (Phase::Save(_), _) => saves.push((byte, event)),
            (_, AccessKind::Write) => {
                payload.entry(byte).or_insert(event);
            }
            (_, AccessKind::Read) => {
                if let Some(writer) =
                    prior_save(&saves, byte, event.phase).or_else(|| payload.get(&byte).copied())
                {
                    first = Some(StorageDependency {
                        space: byte.0,
                        offset: byte.1,
                        writer,
                        reader: event,
                    });
                }
            }
        }
    }
    Ok(first)
}

impl Block {
    /// First dependent read under a stable mapping of **every** event.
    /// For a restore, only writes after its own save count. This includes
    /// other saves when distinct stack bytes are mirrors. A copy reads
    /// before writing at the same iteration. No data equality is inferred.
    pub fn first_mapped_dependency(
        self,
        windows: &[StorageWindow],
    ) -> Result<Option<StorageDependency>, StorageError> {
        find(self, &Windows::new(windows)?)
    }

    /// Require the logical permission, a storage mapping for each possible
    /// byte, and no write through a mirror of a protected range. Include
    /// code and immutable data in the policy to protect them. Dependencies
    /// remain a separate query via [Self::first_mapped_dependency].
    pub fn verify_mapped_memory(
        self,
        windows: &[StorageWindow],
        policy: &Policy<'_>,
    ) -> Result<(), MappedViolation> {
        let windows = Windows::new(windows)?;
        let mut protected = Vec::new();
        for (index, &span) in policy.protected.iter().enumerate() {
            let pieces = windows.project(span).map_err(StorageError::Unmapped)?;
            protected.extend(pieces.map(|piece| (index, piece)));
        }
        for event in self.events() {
            policy
                .check(event.access)
                .map_err(|reason| Violation { event, reason })?;
            let part = windows.byte(event)?;
            if event.access.kind == AccessKind::Write {
                for &(region, piece) in &protected {
                    if let Some((_, alias)) = part.overlap(piece) {
                        return Err(MappedViolation::Alias {
                            event,
                            region,
                            alias,
                        });
                    }
                }
            }
        }
        Ok(())
    }
}

impl<S: MemoryProfile> MappedImage<'_, S> {
    /// Check transfer dependencies with this image's map, requiring
    /// mapping of all reads as well as writes. This is independent of
    /// the image's write protection and data permissions.
    pub fn first_dependency(
        &self,
        block: Block,
    ) -> Result<Option<StorageDependency>, StorageError> {
        find(block, &self.windows)
    }
}

#[cfg(any(feature = "z80", feature = "w65c816"))]
impl<S: crate::memory::block::RepeatProfile> MappedImage<'_, S>
where
    S::AnalysisPoint: typed_isa_core::LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: std::hash::Hash,
{
    /// Apply [Self::verify] with every whole transfer and its continuation.
    /// Every write must be mapped and pass the alias checks. As in the
    /// ordinary image policy, read permissions are logical. Require
    /// [Self::first_dependency] separately to reason about read aliases.
    pub fn verify_repeats(
        &self,
        entry: S::AnalysisPoint,
        locations: &[S::Location],
        inputs: &[(S::Location, u32)],
    ) -> Result<crate::memory::block::RepeatAnalysis<S>, super::MappedError<S::SemanticError>> {
        self.image.verify_repeats_with(
            entry,
            locations,
            inputs,
            &self.policy,
            |input, operand, bytes| self.check_alias(input, operand, bytes),
        )
    }
}

#[cfg(kani)]
mod proofs;
