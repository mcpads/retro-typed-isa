//! Register operands on the paths from an entry through verified callees
//! to an ordinary continuation. The enclosing routine need not be a leaf.

use super::{Error, Function, Machine, Proof, Store, ordinary, verify_observed};
use crate::RegisterValues;
#[cfg(feature = "psx-r3000a")]
use psx_r3000a as psx;
use std::{cell::RefCell, collections::BTreeMap};
use typed_isa_core::LocatedPoint;

/// A caller fragment with one entry, one external fallthrough point and
/// zero or more direct calls. Include the owners, slots, local return sites
/// and every internal branch arm. Keep callee definitions separate.
#[derive(Clone, Copy, Debug)]
pub struct Region<'a, I> {
    /// The sole entry covered by the proof.
    pub entry: u32,
    /// Placed instructions of the caller, in any order.
    pub code: &'a [(u32, I)],
    /// Exact next PC after the last ordinary instruction, outside all bodies.
    pub continuation: u32,
}

/// The checked call graph and the values read by the caller region.
/// All observations are conditional on entering at the declared entry,
/// normal completion and the caller's memory and stack guarantees.
#[derive(Debug)]
pub struct RegionProof<L> {
    /// The region is the root. Its entry is never a callable target.
    pub graph: Proof,
    operands: BTreeMap<u32, RegisterValues<L>>,
}

impl<L> RegionProof<L> {
    /// Register operands immediately before a region instruction, joined
    /// over all arrivals. Unread or untracked locations return unknown
    /// from [RegisterValues::get]. A PC outside the region returns `None`.
    pub fn operands(&self, pc: u32) -> Option<&RegisterValues<L>> {
        self.operands.get(&pc)
    }
}

type Checked<F, L> = Result<RegionProof<L>, Error<F, L>>;

/// Apply the [super::verify_allegrex] scalar convention to a caller
/// region with a declared fallthrough and a closed set of callees.
/// LW at a declared absolute literal imports a little-endian word.
#[cfg(feature = "allegrex")]
pub fn verify_allegrex_region(
    region: Region<'_, ::allegrex::Instruction>,
    callees: &[Function<'_, ::allegrex::Instruction, ::allegrex::Location>],
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    allow: impl Fn(Store<'_, ::allegrex::Location>) -> bool,
) -> Checked<::allegrex::SemanticError, ::allegrex::Location> {
    verify::<::allegrex::Allegrex>(region, callees, alignment, literals, allow)
}

/// Apply the [super::verify_psx] convention to a caller region and a
/// closed set of definitions. Word literals use the [super::verify_psx_with_words]
/// rules. No pending load can cross a call or leave the region.
/// See `verify_sh2_region` for the common obligations.
#[cfg(feature = "psx-r3000a")]
pub fn verify_psx_region(
    region: Region<'_, psx::Instruction>,
    callees: &[Function<'_, psx::Instruction, psx::Location>],
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    allow: impl Fn(Store<'_, psx::Location>) -> bool,
) -> Checked<psx::SemanticError, psx::Location> {
    verify::<psx::PsxR3000A>(region, callees, alignment, literals, allow)
}

/// Verify the caller and all direct callees together using the
/// [super::verify_sh2_with_literals] convention. The region starts with
/// fresh register identities, no pending load and an aligned SP. It must
/// balance SP and fall through to the declared point. Its link need not
/// be restored. Each callee must have a checked body and a normal return.
///
/// Establish the entry, placement, stack, ordinary completion and immutable
/// literals independently. Justify each non-stack write with `allow`, including
/// disjointness from all protected storage and physical aliases. No value
/// carries over to an independent entry or beyond the checked interval.
#[cfg(feature = "sh2")]
pub fn verify_sh2_region(
    region: Region<'_, sh2::Instruction>,
    callees: &[Function<'_, sh2::Instruction, sh2::Location>],
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    allow: impl Fn(Store<'_, sh2::Location>) -> bool,
) -> Checked<sh2::SemanticError, sh2::Location> {
    verify::<sh2::Sh2>(region, callees, alignment, literals, allow)
}

/// As `verify_sh2_region` for the [super::verify_sh4_with_literals]
/// convention. Both primary banks and the selected FPSCR profile must
/// hold throughout the region, all definitions and the continuation.
///
#[doc = concat!("```rust\n", include_str!("../../examples/checked_call_region.rs"), "\n```")]
#[cfg(feature = "sh4")]
pub fn verify_sh4_region(
    region: Region<'_, sh4::Instruction>,
    callees: &[Function<'_, sh4::Instruction, sh4::Location>],
    fpscr: sh4::FpscrState,
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    allow: impl Fn(Store<'_, sh4::Location>) -> bool,
) -> Checked<sh4::SemanticError, sh4::Location> {
    use sh4::{FpuPrecision::*, FpuTransferSize};
    match (fpscr.precision(), fpscr.transfer_size()) {
        (Single, FpuTransferSize::Single) => {
            verify::<sh4::Sh4Pr0Sz0>(region, callees, alignment, literals, allow)
        }
        (Single, FpuTransferSize::Pair) => {
            verify::<sh4::Sh4Pr0Sz1>(region, callees, alignment, literals, allow)
        }
        (Double, FpuTransferSize::Single) => {
            verify::<sh4::Sh4Pr1Sz0>(region, callees, alignment, literals, allow)
        }
        (Double, FpuTransferSize::Pair) => {
            verify::<sh4::Sh4Pr1Sz1>(region, callees, alignment, literals, allow)
        }
    }
}

fn verify<S: Machine>(
    region: Region<'_, S::Instruction>,
    callees: &[Function<'_, S::Instruction, S::Location>],
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    allow: impl Fn(Store<'_, S::Location>) -> bool,
) -> Checked<S::SemanticError, S::Location>
where
    S::Instruction: Clone,
{
    if let Some(f) = callees
        .iter()
        .find(|f| f.code.is_none() || !f.exit_jumps.is_empty() || !f.callbacks.is_empty())
    {
        return Err(Error::Contract(f.entry));
    }
    let mut functions = Vec::with_capacity(1 + callees.len());
    let mut root = Function::new(region.entry, region.code, Default::default());
    root.continuation = Some(region.continuation);
    functions.push(root);
    functions.extend_from_slice(callees);

    let operands = RefCell::new(BTreeMap::new());
    let checked = verify_observed::<S>(
        &functions,
        alignment,
        literals,
        None,
        |s| ordinary(allow(s)),
        |entry, _, step, values| {
            if entry == region.entry {
                // The worklist revisits a node with its joined state. Keep
                // only actual operands, whose readiness was checked here.
                let mut reads = values.clone();
                reads.0.retain(|(l, _)| step.semantics.may_read::<S>(l));
                operands
                    .borrow_mut()
                    .insert(step.point.code_location(), reads);
            }
        },
    )?;
    Ok(RegionProof {
        graph: checked.graph,
        operands: operands.into_inner(),
    })
}
