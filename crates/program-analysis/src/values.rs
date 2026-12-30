//! Conservative register facts along paths through a closed routine.

#[cfg(kani)]
mod proofs;

use crate::{ReadyError, RegisterProfile, invalid_register, paths, writes};
use std::{hash::Hash, ops::RangeInclusive};
use typed_isa_core::{LocatedPoint, PathAction, PathError, PathPolicy, PathStep, StorageRelation};

/// A register fact common to every incoming path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterValue<L> {
    /// No useful constraint, including an untracked source.
    Unknown,
    /// Exact bit pattern in the selected register view. For example,
    /// a VR4300 GPR constant represents the sign extension of these
    /// 32 bits. R5900 views can refer to separate words of one GPR.
    Constant(u32),
    /// The named register's *entry* value plus a signed offset modulo 2^32.
    EntryOffset {
        /// Identity at entry, even if this register has since changed.
        base: L,
        /// Displacement in bytes when used as an address.
        offset: i32,
    },
    /// Inclusive unsigned bounds. Intermediate values need not be attainable.
    UnsignedRange {
        /// Least possible value or a lower bound.
        min: u32,
        /// Greatest possible value or an upper bound.
        max: u32,
    },
}

impl<L> From<Option<u32>> for RegisterValue<L> {
    fn from(value: Option<u32>) -> Self {
        value.map_or(Self::Unknown, Self::Constant)
    }
}

impl<L> RegisterValue<L> {
    /// Only a proved constant qualifies.
    pub fn constant(&self) -> Option<u32> {
        match self {
            Self::Constant(n) => Some(*n),
            _ => None,
        }
    }

    /// Displacement from a particular entry register, if proved.
    pub fn offset_from(&self, entry: &L) -> Option<i32>
    where
        L: Eq,
    {
        match self {
            Self::EntryOffset { base, offset } if base == entry => Some(*offset),
            _ => None,
        }
    }

    /// Bounds usable for checked indexing. Entry bases have no numeric bounds.
    pub fn unsigned_range(&self) -> Option<RangeInclusive<u32>> {
        match self {
            Self::Constant(n) => Some(*n..=*n),
            Self::UnsignedRange { min, max } => Some(*min..=*max),
            _ => None,
        }
    }

    /// Bound a base-plus-displacement access. Reject unknown or relative
    /// bases, zero width and address wrap, including for negative offsets.
    /// This uses unsigned 32-bit coordinates. Use the profile's
    /// [memory operands](crate::RegisterAnalysis::memory_operands) for
    /// signed address projections, segment bases or bus translations.
    pub fn access_span(&self, displacement: i32, width: u32) -> Option<ByteSpan> {
        let bases = self.unsigned_range()?;
        if bases.is_empty() {
            return None;
        }
        Some(ByteSpan {
            first: bases.start().checked_add_signed(displacement)?,
            last: bases
                .end()
                .checked_add_signed(displacement)?
                .checked_add(width.checked_sub(1)?)?,
        })
    }
}

/// Nonempty, inclusive byte extent in an absolute or allocation-relative
/// 32-bit address space. The last address may be `u32::MAX`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteSpan {
    first: u32,
    last: u32,
}

impl ByteSpan {
    /// All 32-bit addresses. This does not include unresolved operands.
    pub const ALL: Self = Self {
        first: 0,
        last: u32::MAX,
    };

    /// One access. Reject a zero width or a last byte beyond the address space.
    pub fn new(first: u32, width: u32) -> Option<Self> {
        Some(Self {
            first,
            last: first.checked_add(width.checked_sub(1)?)?,
        })
    }

    /// Bound all accesses at `base + index * stride`, including the final
    /// byte of each access. Includes any gaps. Reject an empty index set,
    /// zero stride, zero width or arithmetic overflow.
    pub fn indexed(
        base: u32,
        indices: RangeInclusive<u32>,
        stride: u32,
        width: u32,
    ) -> Option<Self> {
        if indices.is_empty() || stride == 0 {
            return None;
        }
        let address = |i: u32| base.checked_add(i.checked_mul(stride)?);
        Some(Self {
            first: address(*indices.start())?,
            last: address(*indices.end())?.checked_add(width.checked_sub(1)?)?,
        })
    }

    /// First byte, inclusive.
    pub fn first(self) -> u32 {
        self.first
    }

    /// Last byte, inclusive.
    pub fn last(self) -> u32 {
        self.last
    }

    /// Whether every byte of the other extent lies within this one.
    pub fn contains(self, other: Self) -> bool {
        self.first <= other.first && other.last <= self.last
    }

    /// Whether the two extents share any byte.
    pub fn overlaps(self, other: Self) -> bool {
        self.first <= other.last && other.first <= self.last
    }
}

/// Snapshot of the requested registers at one step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterValues<L>(pub(crate) Vec<(L, RegisterValue<L>)>);

impl<L: Clone + Eq> RegisterValues<L> {
    /// Untracked locations return [RegisterValue::Unknown].
    pub fn get(&self, location: &L) -> RegisterValue<L> {
        self.0
            .iter()
            .find(|(l, _)| l == location)
            .map_or(RegisterValue::Unknown, |(_, value)| value.clone())
    }

    fn join(&self, other: &Self) -> Self {
        let mut result = self.clone();
        for ((_, value), (_, incoming)) in result.0.iter_mut().zip(&other.0) {
            if value != incoming {
                *value = RegisterValue::Unknown;
            }
        }
        result
    }

    // The callback sees the slot result. At the resume point only
    // architectural constants survive an opaque call.
    fn finish_step<S: RegisterProfile<Location = L>>(&mut self, action: PathAction) {
        if action == PathAction::ResumeCall {
            for (location, value) in &mut self.0 {
                *value = S::initial(location).into();
            }
        }
    }

    pub(crate) fn after<S: RegisterProfile<Location = L>>(&self, step: &PathStep<'_, S>) -> Self {
        self.transfer::<S>(step.instruction, step.point, step.semantics)
    }

    pub(crate) fn transfer<S: RegisterProfile<Location = L>>(
        &self,
        instruction: &S::Instruction,
        point: &S::AnalysisPoint,
        semantics: &typed_isa_core::ProfileSemantics<S>,
    ) -> Self {
        let mut result = self.clone();
        let delayed = S::delayed(instruction);
        for (location, value) in &mut result.0 {
            let effects = writes::<S>(semantics, location);
            if delayed
                .as_ref()
                .is_some_and(|l| S::storage_relation(l, location) != StorageRelation::Disjoint)
            {
                *value = RegisterValue::Unknown;
            } else if let Some(overlap) = effects.overlap {
                *value = overlap
                    .constant::<S>(instruction, point, location, semantics, |l| {
                        self.get(l).constant()
                    })
                    .into();
            } else if effects.possible {
                *value = RegisterValue::Unknown;
            } else if effects.exact {
                *value = S::value(instruction, point, location, |l| self.get(l));
            }
        }
        result
    }
}

/// Invalid tracked register list or a failure at a particular instruction.
#[derive(Debug, thiserror::Error)]
pub enum ValuePathError<F, L, E> {
    /// Duplicate or unsupported tracked location.
    #[error("invalid register at query index {0}")]
    Register(usize),
    /// Input is untracked, repeated or invalid at the selected entry.
    #[error("invalid entry constant at input index {0}")]
    Input(usize),
    /// The underlying path, readiness or consumer check failed.
    #[error(transparent)]
    Path(#[from] PathError<F, ReadyError<L, E>>),
}

pub(crate) fn entry_values<S: RegisterProfile>(
    entry: &S::AnalysisPoint,
    locations: &[S::Location],
    inputs: &[(S::Location, u32)],
) -> Result<RegisterValues<S::Location>, usize> {
    let mut entry_values = RegisterValues(
        locations
            .iter()
            .map(|l| {
                let value = match S::initial(l) {
                    Some(n) => RegisterValue::Constant(n),
                    None if S::entry_base(l) => RegisterValue::EntryOffset {
                        base: l.clone(),
                        offset: 0,
                    },
                    None => RegisterValue::Unknown,
                };
                (l.clone(), value)
            })
            .collect(),
    );
    for (i, (arg, n)) in inputs.iter().enumerate() {
        let Some((_, value)) = entry_values.0.iter_mut().find(|(l, _)| l == arg) else {
            return Err(i);
        };
        if value.constant().is_some() || !S::accepts_input(entry, arg, *n) {
            return Err(i);
        }
        *value = RegisterValue::Constant(*n);
    }
    Ok(entry_values)
}

/// Check [crate::verify_ready_paths] with additional register facts.
/// Track every source needed for folding. The callback receives the values
/// before and after the instruction, in that order. Use the former for
/// address operands and the latter for arguments after a call's slot.
/// On [PathAction::ResumeCall] only architectural constants survive.
///
/// The caller's state and pending register must agree exactly at every
/// join. Differing register facts become unknown. A changed input triggers
/// a new visit, including on backedges. Require positive evidence for
/// each check, and keep counts or other path obligations in the caller's
/// state. See [typed_isa_core::FlowGraph::verify_paths_with_join].
pub fn verify_value_paths<S: RegisterProfile, T: Clone + Eq, E>(
    code: &[(S::CodeLocation, S::Instruction)],
    entry: S::AnalysisPoint,
    locations: &[S::Location],
    initial: T,
    visit: impl Fn(
        PathStep<'_, S>,
        &mut T,
        &RegisterValues<S::Location>,
        &RegisterValues<S::Location>,
    ) -> Result<PathAction, E>,
) -> Result<(), ValuePathError<S::SemanticError, S::Location, E>>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    verify_value_paths_with_inputs::<S, _, _>(code, entry, locations, &[], initial, visit)
}

/// As [verify_value_paths], assuming a set of constant entry arguments.
/// Each argument must be tracked, distinct and admitted by
/// [RegisterProfile::accepts_input].
/// A result applies only to the supplied inputs. No argument survives an
/// externally summarized call or overrides an architectural constant.
pub fn verify_value_paths_with_inputs<S: RegisterProfile, T: Clone + Eq, E>(
    code: &[(S::CodeLocation, S::Instruction)],
    entry: S::AnalysisPoint,
    locations: &[S::Location],
    inputs: &[(S::Location, u32)],
    initial: T,
    visit: impl Fn(
        PathStep<'_, S>,
        &mut T,
        &RegisterValues<S::Location>,
        &RegisterValues<S::Location>,
    ) -> Result<PathAction, E>,
) -> Result<(), ValuePathError<S::SemanticError, S::Location, E>>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    verify_value_paths_with_policy::<S, _, _>(
        code,
        entry,
        locations,
        inputs,
        initial,
        PathPolicy::default(),
        visit,
    )
}

/// As [verify_value_paths_with_inputs], with an explicit [PathPolicy].
/// Edge refinements see only the caller's state. They cannot modify the
/// register facts or pending results. All successors must be checked,
/// including the direct bypass of an annulled delay slot. Only executed
/// slots contribute a register result on the way to a destination.
///
/// For every proposed indirect call, justify the target or external
/// interface before the slot and check its preconditions after the slot.
/// As for direct calls, resuming forgets all nonconstant registers.
pub fn verify_value_paths_with_policy<S: RegisterProfile, T: Clone + Eq, E>(
    code: &[(S::CodeLocation, S::Instruction)],
    entry: S::AnalysisPoint,
    locations: &[S::Location],
    inputs: &[(S::Location, u32)],
    initial: T,
    policy: PathPolicy<'_, S::AnalysisPoint, T>,
    visit: impl Fn(
        PathStep<'_, S>,
        &mut T,
        &RegisterValues<S::Location>,
        &RegisterValues<S::Location>,
    ) -> Result<PathAction, E>,
) -> Result<(), ValuePathError<S::SemanticError, S::Location, E>>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    if let Some(i) = invalid_register::<S>(locations) {
        return Err(ValuePathError::Register(i));
    }
    let entry_values =
        entry_values::<S>(&entry, locations, inputs).map_err(ValuePathError::Input)?;
    let refine = |src, dst, state: &mut (T, RegisterValues<S::Location>)| {
        if let Some(update) = policy.refine {
            update(src, dst, &mut state.0);
        }
    };
    paths::verify_pending::<S, _, _>(
        code,
        entry,
        (initial, entry_values),
        |(a, left), (b, right)| (a == b).then(|| (a.clone(), left.join(right))),
        None,
        paths::Edges::Routine(typed_isa_core::PathRoutes {
            local_jumps: &[],
            policy: PathPolicy {
                indirect: policy.indirect,
                refine: policy.refine.map(|_| &refine as _),
            },
        }),
        |step, (state, values)| {
            let mut after = values.after::<S>(&step);
            let action = visit(step, state, values, &after)?;
            after.finish_step::<S>(action);
            *values = after;
            Ok(action)
        },
    )?;
    Ok(())
}
