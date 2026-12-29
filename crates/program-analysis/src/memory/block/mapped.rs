//! Results for complete transfers under an explicit, stable storage map.
use super::{Event, Violation};
use crate::memory::StorageError;

/// First interfering pair in storage order of execution. The original
/// logical addresses are retained on both events and may differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageDependency {
    /// Caller-defined storage space.
    pub space: u32,
    /// Byte offset within that space.
    pub offset: u32,
    /// Earliest interfering write.
    pub writer: Event,
    /// Earliest affected payload read or restore.
    pub reader: Event,
}

/// Failure to authorize a complete transfer through fixed windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MappedViolation {
    /// The windows are invalid or a required byte is unmapped.
    #[error(transparent)]
    Storage(#[from] StorageError),
    /// A logical byte was denied.
    #[error(transparent)]
    Logical(#[from] Violation),
    /// A permitted logical write reaches protected storage through a mirror.
    #[error("event {event:?} aliases protected region {region} at {alias:#010x}")]
    Alias {
        /// Denied byte write, including its transfer phase.
        event: Event,
        /// Index in the logical policy's protected ranges.
        region: usize,
        /// Corresponding logical byte in that protected range.
        alias: u32,
    },
}
