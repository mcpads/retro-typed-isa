//! Errors from checking untrusted arrival sets against an existing graph.
//! All site numbers use the original inventory, not graph order.
use super::Violation;

/// A malformed proposal, a failed inclusion or a memory obligation.
/// The underlying error retains the input index and operand when known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CertificateError<E = Violation> {
    /// There must be one state list per structural graph point.
    #[error("expected {expected} graph points, received {actual}")]
    PointCount {
        /// Number of structural graph points.
        expected: usize,
        /// Number of supplied lists.
        actual: usize,
    },
    /// The key, number of tracked registers or value representation is invalid.
    #[error("invalid state {state} at input {input}")]
    InvalidState {
        /// Original instruction index.
        input: usize,
        /// Row in that instruction's proposal.
        state: usize,
    },
    /// At least one independent entry state is absent.
    #[error("the certificate omits an initial state")]
    MissingEntry,
    /// The destination omits at least one possible result of this edge.
    #[error("uncovered successor from input {input} to input {successor}")]
    MissingSuccessor {
        /// Original instruction index.
        input: usize,
        /// Original destination index.
        successor: usize,
    },
    /// An instruction, address, access policy or image protection failed.
    #[error(transparent)]
    Obligation(#[from] E),
}
