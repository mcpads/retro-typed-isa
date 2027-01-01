//! Place one checked call tree on a fixed, possibly mirrored memory map.
//!
//! A call proof's peak covers private storage below entry SP. Arguments
//! and individual save outputs belong to its caller. The placement must
//! preserve distinct identities for all those bytes and for the complete
//! supplied code, literal and tracked word inventory, including detached
//! definitions. A gap between save outputs creates no reservation.
//!
//! Consumers establish the map, read/write permissions, initial contents,
//! external code, non-stack store permissions and asynchronous isolation.
use super::{
    Function, Policy, Proof,
    limits::{Boundary, LimitCertificate, LimitError, StackReport},
};
use crate::{
    ByteSpan,
    memory::{StorageError, StorageWindow, image::storage::stack::StackIndex},
};
use std::collections::BTreeMap;

/// A concrete call site's storage assumptions in 32-bit CPU byte addresses.
#[derive(Debug, Clone, Copy)]
pub struct StackPlacement<'a> {
    /// Entry SP, aligned as required when constructing the proof.
    pub sp: u32,
    /// Inclusive allocation covering the private and caller-owned bytes.
    pub allocation: ByteSpan,
    /// Complete stable mapping for all required bytes.
    pub windows: &'a [StorageWindow],
    /// Additional spans with which no stack byte may share storage.
    /// These may overlap each other or the fixed inventory.
    pub protected: &'a [ByteSpan],
}

/// One check of the stack budget and its physical separation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedStack {
    /// The checked peak, witness and any external assumptions.
    pub report: StackReport,
    /// All bytes from SP − peak through SP − 1, empty at zero peak.
    pub private: Option<ByteSpan>,
    /// Writable incoming argument area starting at SP, if any.
    pub arguments: Option<ByteSpan>,
    /// Separate four-byte save outputs in ascending address order.
    pub saves: Vec<ByteSpan>,
}

/// Identity of a byte conflicting with a reserved byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackTarget {
    /// Any private, argument or save byte, including a mirror within one span.
    Stack,
    /// Instruction starting at this address.
    Instruction(u32),
    /// Immutable pool word starting at this address.
    Literal(u32),
    /// Tracked writable word starting at this address.
    Word(u32),
    /// Index in [StackPlacement::protected].
    Protected(usize),
}

/// Failure to place a checked stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PlacementError {
    /// The conditional bound failed.
    #[error(transparent)]
    Limit(#[from] LimitError),
    /// The map is invalid, incomplete or aliases fixed inventory bytes.
    #[error(transparent)]
    Storage(#[from] StorageError),
    /// The entry SP violates the proof's call alignment.
    #[error("SP {sp:#010x} requires alignment {alignment}")]
    Alignment {
        /// Entry pointer.
        sp: u32,
        /// Required alignment in bytes.
        alignment: u32,
    },
    /// A private, argument or save byte is outside the 32-bit domain.
    #[error("stack reservation wraps")]
    Range,
    /// A nonempty stack interval exceeds the supplied allocation.
    #[error("stack reservation {bytes:?} outside allocation")]
    Outside {
        /// Entire interval that failed.
        bytes: ByteSpan,
    },
    /// A reserved byte and another byte have the same storage identity.
    #[error("stack byte {address:#010x} aliases {target:?} at {other:#010x}")]
    Alias {
        /// CPU byte in a reservation.
        address: u32,
        /// CPU byte in the conflicting interval.
        other: u32,
        /// Source of that interval.
        target: StackTarget,
    },
}

#[derive(Debug)]
struct Incoming {
    arguments: u32,
    saves: Vec<u32>,
}

// Retain the verified inventory. No caller-supplied list of instructions
// or save offsets can silently weaken a later placement check.
#[derive(Debug)]
pub(super) struct Layout {
    alignment: u32,
    pub(super) fixed: Vec<(ByteSpan, StackTarget)>,
    pub(super) stores: super::aliases::Stores,
    incoming: BTreeMap<u32, Incoming>,
}

impl Layout {
    pub(super) fn new<I, L, A>(
        functions: &[Function<'_, I, L>],
        sites: &super::inventory::Sites,
        width: u32,
        policy: &Policy<'_, L, A>,
    ) -> Self {
        let fixed = sites
            .keys()
            .map(|&pc| (pc, width, StackTarget::Instruction(pc)))
            .chain(
                policy
                    .literals
                    .keys()
                    .map(|&a| (a, 4, StackTarget::Literal(a))),
            )
            .chain(policy.words.iter().map(|&a| (a, 4, StackTarget::Word(a))))
            .map(|(a, n, t)| (ByteSpan::new(a, n).expect("aligned fixed-width item"), t))
            .collect();
        let incoming = functions
            .iter()
            .filter(|f| f.code.is_some())
            .map(|f| {
                let mut saves: Vec<_> = f.contract.saves.iter().map(|&(at, _)| at).collect();
                saves.sort_unstable();
                (
                    f.entry,
                    Incoming {
                        arguments: f.contract.stack_arguments,
                        saves,
                    },
                )
            })
            .collect();
        Self {
            alignment: policy.alignment,
            fixed,
            stores: policy.stores.take(),
            incoming,
        }
    }
}

impl StackPlacement<'_> {
    fn require(&self, first: u32, width: u32) -> Result<Option<ByteSpan>, PlacementError> {
        if width == 0 {
            return Ok(None);
        }
        let bytes = ByteSpan::new(first, width).ok_or(PlacementError::Range)?;
        if !self.allocation.contains(bytes) {
            return Err(PlacementError::Outside { bytes });
        }
        Ok(Some(bytes))
    }

    fn private(&self, peak: u32) -> Result<Option<ByteSpan>, PlacementError> {
        self.require(
            self.sp.checked_sub(peak).ok_or(PlacementError::Range)?,
            peak,
        )
    }

    fn save(&self, offset: u32) -> Result<ByteSpan, PlacementError> {
        let first = self.sp.checked_add(offset).ok_or(PlacementError::Range)?;
        Ok(self.require(first, 4)?.expect("nonempty save"))
    }
}

impl LimitCertificate {
    /// Check a candidate with [Self::check] against the original proof,
    /// then apply the same placement rules as [Proof::verify_stack_storage].
    /// Neither the budget inventory nor the stack layout comes from the
    /// proposed peaks.
    pub fn check_storage(
        &self,
        proof: &Proof,
        root: u32,
        limit: u32,
        budgets: &[(Boundary, u32)],
        placement: StackPlacement<'_>,
    ) -> Result<PlacedStack, PlacementError> {
        let report = self.check(proof, root, limit, budgets)?;
        proof.place_stack(report, placement).map(|(stack, _)| stack)
    }
}

impl Proof {
    /// Check [Self::verify_stack_limit] and place its *entire* reservation.
    /// Include the root's own argument and output areas. Other functions'
    /// incoming areas have already been checked against their callers.
    /// The inclusive limit counts only additional depth below entry SP.
    ///
    /// Every required byte must have a storage identity. External and
    /// continuation code outside the inventory is the caller's responsibility.
    /// Include such regions in [StackPlacement::protected] as appropriate.
    pub fn verify_stack_storage(
        &self,
        root: u32,
        limit: u32,
        budgets: &[(Boundary, u32)],
        placement: StackPlacement<'_>,
    ) -> Result<PlacedStack, PlacementError> {
        let report = self.verify_stack_limit(root, limit, budgets)?;
        self.place_stack(report, placement).map(|(stack, _)| stack)
    }

    pub(super) fn place_stack(
        &self,
        report: StackReport,
        placement: StackPlacement<'_>,
    ) -> Result<(PlacedStack, StackIndex<StackTarget>), PlacementError> {
        let alignment = self.layout.alignment;
        if !placement.sp.is_multiple_of(alignment) {
            return Err(PlacementError::Alignment {
                sp: placement.sp,
                alignment,
            });
        }
        let incoming = &self.layout.incoming[&report.root()];
        let private = placement.private(report.peak())?;
        let arguments = placement.require(placement.sp, incoming.arguments)?;
        let saves = incoming
            .saves
            .iter()
            .map(|&offset| placement.save(offset))
            .collect::<Result<Vec<_>, _>>()?;
        let reserved = private
            .into_iter()
            .chain(arguments)
            .chain(saves.iter().copied());
        let index = placement.check_storage(&self.layout.fixed, reserved)?;
        Ok((
            PlacedStack {
                report,
                private,
                arguments,
                saves,
            },
            index,
        ))
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    // Use mathematical offsets, independent of the checked arithmetic
    // and interval endpoints used to construct the actual reservation.
    #[kani::proof]
    fn placed_bytes() {
        let sp: u32 = kani::any();
        let probe: u32 = kani::any();
        let peak: u32 = kani::any();
        let offset: u32 = kani::any();
        let args: u32 = kani::any();
        let placement = StackPlacement {
            sp,
            allocation: ByteSpan::ALL,
            windows: &[],
            protected: &[],
        };
        let distance = i64::from(probe) - i64::from(sp);
        let member = |b: ByteSpan| b.first() <= probe && probe <= b.last();
        let private = placement.private(peak);
        assert_eq!(private.is_ok(), peak <= sp);
        if let Ok(bytes) = private {
            assert_eq!(bytes.is_some(), peak != 0);
            assert_eq!(
                bytes.is_some_and(member),
                distance < 0 && -distance <= i64::from(peak)
            );
        }
        let arguments = placement.require(sp, args);
        assert_eq!(
            arguments.is_ok(),
            u64::from(sp) + u64::from(args) <= 1u64 << 32
        );
        if let Ok(bytes) = arguments {
            assert_eq!(
                bytes.is_some_and(member),
                0 <= distance && distance < i64::from(args)
            );
        }
        let save = placement.save(offset);
        assert_eq!(
            save.is_ok(),
            u64::from(sp) + u64::from(offset) + 4 <= 1u64 << 32
        );
        if let Ok(bytes) = save {
            let relative = distance - i64::from(offset);
            assert_eq!(member(bytes), (0..4).contains(&relative));
        }
    }
}
