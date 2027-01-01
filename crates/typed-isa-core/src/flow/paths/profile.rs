//! Select an existing compatible profile by the full propagated point.
use crate::{InstructionBytes, ProfileSemanticsResult, StaticSemantics, TypedIsa};
use std::num::NonZeroUsize;

type Encoder<S> =
    fn(&<S as TypedIsa>::Instruction, &<S as TypedIsa>::CodeLocation) -> Option<NonZeroUsize>;
type ExactEncoder<S> =
    fn(&<S as TypedIsa>::Instruction, &<S as TypedIsa>::CodeLocation) -> Option<InstructionBytes>;
type Resolve<S> = fn(
    &<S as TypedIsa>::Instruction,
    &<S as StaticSemantics>::AnalysisPoint,
) -> ProfileSemanticsResult<S>;

/// An exact profile sharing the representation and architectural facts of
/// `S`. Its encoder and static semantics are always selected together.
/// See [crate::FlowGraph::verify_paths_with_profiles].
pub struct PathProfile<S: StaticSemantics> {
    pub(super) resolve: Resolve<S>,
    encode: Encoder<S>,
    exact: ExactEncoder<S>,
}

impl<S: StaticSemantics> PathProfile<S> {
    /// Select a compatible profile. It must also share `S`'s storage
    /// relation, slot context transfer and profile invalidation rules.
    pub fn of<T>() -> Self
    where
        T: StaticSemantics<
                Instruction = S::Instruction,
                CodeLocation = S::CodeLocation,
                AnalysisPoint = S::AnalysisPoint,
                Location = S::Location,
                IndirectTarget = S::IndirectTarget,
                Boundary = S::Boundary,
                Reference = S::Reference,
                SemanticError = S::SemanticError,
            >,
    {
        Self {
            resolve: T::semantics,
            exact: |op, at| {
                let bytes = T::encode_one(op, at).ok()?;
                let exact = T::with_decoded(bytes.as_slice(), at, |decoded, source| {
                    &decoded == op && source == bytes.as_slice()
                })
                .ok()?;
                exact.then_some(bytes)
            },
            encode: |op, at| T::encode_one(op, at).ok().map(|bytes| bytes.len()),
        }
    }

    /// Encode at this location and require exact decoding under the same
    /// selected profile. Returns `None` for aliases that decode to another
    /// typed instruction, a different extent or invalid placement.
    pub fn exact_bytes(
        &self,
        op: &S::Instruction,
        at: &S::CodeLocation,
    ) -> Option<InstructionBytes> {
        (self.exact)(op, at)
    }

    /// Exact placed encoding length under the selected profile, or None
    /// if the instruction cannot be encoded there.
    pub fn encoded_len(&self, op: &S::Instruction, at: &S::CodeLocation) -> Option<NonZeroUsize> {
        (self.encode)(op, at)
    }
}
pub(super) type Selector<'a, S> = dyn Fn(
        &<S as StaticSemantics>::AnalysisPoint,
    ) -> Result<PathProfile<S>, <S as StaticSemantics>::SemanticError>
    + 'a;
