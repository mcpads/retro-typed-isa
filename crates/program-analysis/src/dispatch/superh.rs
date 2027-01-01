//! A local indexed jump and optional verification of its call trees.
use super::{Arm, ArmContract, ArmError, VerifiedArms};
use crate::{
    ByteSpan,
    memory::{Policy, StorageError},
};
use typed_isa_core::StorageRelation;

mod prefix;
use prefix::{Pattern, bind, verify};

/// The incoming base register and the exact table it points to. The caller
/// establishes this register value, an unsigned R0 in the declared domain,
/// the installed code and table bytes, and their stability through return.
#[derive(Clone, Copy, Debug)]
pub struct SuperhTable<'a, R> {
    /// Register holding the first byte address on entry.
    pub base_register: R,
    /// Four-byte aligned logical address of row zero.
    pub base: u32,
    /// Immutable longwords in the selected profile's data byte order.
    pub bytes: &'a [u8],
    /// Expected destinations for R0 in 0..destinations.len(). Repeats are
    /// allowed. There is no fallback or implicit bounds check.
    pub destinations: &'a [u32],
}

/// Failure to establish the dispatch prefix or its continuations.
#[derive(Debug, thiserror::Error)]
pub enum SuperhError<F, L> {
    /// Invalid length, alignment, extent, encoding or overlapping inventory.
    #[error("invalid SuperH dispatch placement")]
    Placement,
    /// An instruction, operand, slot or context violates the prefix.
    #[error("invalid SuperH dispatch instruction at {0:#010x}")]
    Instruction(u32),
    /// The row contains a misaligned or unexpected destination.
    #[error("invalid destination {actual:#010x} for selector {selector}")]
    Destination {
        /// Incoming R0.
        selector: u32,
        /// Longword read in the profile's data byte order.
        actual: u32,
    },
    /// A four-byte read is outside the policy or its address is unproved.
    #[error("unapproved dispatch read for selector {0}")]
    Read(u32),
    /// The prefix writes a register the caller requires to be preserved.
    #[error("dispatch prefix writes preserved {0:?}")]
    Preserve(L),
    /// The storage map cannot place the entire fixed inventory.
    #[error(transparent)]
    Storage(#[from] StorageError),
    /// One destination, callee, contract or placement failed verification.
    #[error(transparent)]
    Arms(#[from] ArmError<F, L>),
}

type Route<L> = (u32, Vec<(L, u32)>);

/// Facts up to and including the JMP slot, with one route per selector.
/// No claim is made about the code at a destination or physical aliases.
#[derive(Debug)]
pub struct SuperhPrefix<L> {
    code: ByteSpan,
    table: ByteSpan,
    jump: u32,
    routes: Vec<Route<L>>,
    inputs: Vec<L>,
    writes: Vec<L>,
    relation: fn(&L, &L) -> StorageRelation,
}

impl<L: Copy + Eq> SuperhPrefix<L> {
    /// Logical extent through the jump slot, inclusive.
    pub fn code(&self) -> ByteSpan {
        self.code
    }

    /// Logical extent of all checked longwords.
    pub fn table(&self) -> ByteSpan {
        self.table
    }

    /// Targets in selector order. Equal destinations retain distinct inputs.
    pub fn cases(&self) -> impl ExactSizeIterator<Item = u32> + '_ {
        self.routes.iter().map(|r| r.0)
    }

    /// Address of the JMP that samples the destination before its slot.
    pub fn jump(&self) -> u32 {
        self.jump
    }

    /// Exact target, or None for a selector outside the entry contract.
    pub fn destination(&self, selector: u32) -> Option<u32> {
        self.routes.get(selector as usize).map(|r| r.0)
    }

    /// A known non-SP GPR argument after the slot, absent when unknown or
    /// outside the table. A copy of an unspecified SP stays unknown.
    pub fn arm_input(&self, selector: u32, location: L) -> Option<u32> {
        self.routes
            .get(selector as usize)?
            .1
            .iter()
            .find_map(|&(r, v)| (r == location).then_some(v))
    }

    /// Could the prefix, including the slot, read this incoming register
    /// before replacing it? Does not include demand inside an arm or caller.
    pub fn reads_input(&self, location: L) -> bool {
        self.inputs
            .iter()
            .any(|r| (self.relation)(r, &location) != StorageRelation::Disjoint)
    }

    /// Could the prefix, including its slot, write this register? Includes
    /// writes that reproduce the input. Arm guarantees apply separately.
    pub fn may_write(&self, location: L) -> bool {
        self.writes
            .iter()
            .any(|r| (self.relation)(r, &location) != StorageRelation::Disjoint)
    }
}

/// Selector-ordered destinations and the closed verification of their bodies.
#[derive(Debug)]
pub struct SuperhCalls<L> {
    prefix: SuperhPrefix<L>,
    arms: VerifiedArms,
}

impl<L: Copy + Eq> SuperhCalls<L> {
    /// Local evidence from the same verification, before any arm executes.
    pub fn prefix(&self) -> &SuperhPrefix<L> {
        &self.prefix
    }

    /// Address of the JMP before the slot.
    pub fn jump(&self) -> u32 {
        self.prefix.jump()
    }

    /// Destination captured by the JMP, if the selector is in range.
    pub fn destination(&self, selector: u32) -> Option<u32> {
        self.prefix.destination(selector)
    }

    /// A known non-SP GPR input after the slot.
    pub fn arm_input(&self, selector: u32, location: L) -> Option<u32> {
        self.prefix.arm_input(selector, location)
    }

    /// Whether the prefix can read the incoming value before replacing it.
    pub fn reads_input(&self, location: L) -> bool {
        self.prefix.reads_input(location)
    }

    /// Whether the prefix, including the slot, can write this register.
    pub fn may_write(&self, location: L) -> bool {
        self.prefix.may_write(location)
    }

    /// Checked roots, transitive calls and maximum additional stack depth.
    pub fn arms(&self) -> &VerifiedArms {
        &self.arms
    }
}

// Keep the two typed grammars identical. No instruction scanning or
// register-name matching is involved. The profiles check the placed code.
macro_rules! pattern {
    ($cpu:ident, $prefix:ident, $table:ident, $reg:expr, $read:expr) => {{
        use $cpu::{Instruction as I, Register as R};
        use SuperhError::{Instruction, Placement};
        let reg = $reg;
        let [(start, scale), (load_pc, load), (jump_pc, jump), (slot_pc, slot)] = $prefix else {
            return Err(Placement);
        };
        if !matches!(scale, I::Shll2 { rn: R::R0 }) {
            return Err(Instruction(*start));
        }
        let I::MovLR0LoadIndexed { rm, rn } = *load else {
            return Err(Instruction(*load_pc));
        };
        if rm != $table.base_register || rm == rn
            || matches!(rm, R::R0 | R::R15) || matches!(rn, R::R0 | R::R15) {
            return Err(Instruction(*load_pc));
        }
        if !matches!(*jump, I::Jmp { rm } if rm == rn) {
            return Err(Instruction(*jump_pc));
        }
        let output = match *slot {
            I::Nop => None,
            I::MovReg { rn, .. } | I::MovImm { rn, .. } if rn != R::R15 => Some(reg(rn)),
            _ => return Err(Instruction(*slot_pc)),
        };
        Pattern {
            selector: reg(R::R0), base: reg(rm), pointer: reg(rn), output,
            read: $read,
        }
    }};
}

#[cfg(feature = "sh2")]
fn sh2_pattern(
    prefix: &[(u32, sh2::Instruction)],
    table: SuperhTable<'_, sh2::Register>,
) -> Result<Pattern<sh2::Location>, SuperhError<sh2::SemanticError, sh2::Location>> {
    Ok(pattern!(
        sh2,
        prefix,
        table,
        sh2::Location::Register,
        u32::from_be_bytes
    ))
}

#[cfg(feature = "sh4")]
fn sh4_pattern(
    prefix: &[(u32, sh4::Instruction)],
    table: SuperhTable<'_, sh4::Register>,
) -> Result<Pattern<sh4::Location>, SuperhError<sh4::SemanticError, sh4::Location>> {
    Ok(pattern!(
        sh4,
        prefix,
        table,
        |r| sh4::Location::General(sh4::GeneralRegisterLocation::Primary(r)),
        u32::from_le_bytes
    ))
}

/// Check the big-endian SH-2 lookup of [verify_sh2_calls] through the slot.
/// Supply the [SuperhTable] entry assumptions, a logical read policy and
/// optionally the incoming SP for a slot that copies R15. The caller checks
/// physical placement, target bodies and any continuing contracts.
#[cfg(feature = "sh2")]
pub fn verify_sh2_prefix(
    prefix: &[(u32, sh2::Instruction)],
    table: SuperhTable<'_, sh2::Register>,
    sp: Option<u32>,
    memory: &Policy<'_>,
) -> Result<SuperhPrefix<sh2::Location>, SuperhError<sh2::SemanticError, sh2::Location>> {
    let shape = sh2_pattern(prefix, table)?;
    bind::<sh2::Sh2>(prefix, table, shape, sp, memory, &[], |_| {})
}

/// Check the primary-bank little-endian SH-4 lookup of [verify_sh4_calls]
/// through the slot. Supply the [SuperhTable] entry assumptions and a
/// logical read policy. Omit SP when no value is known. The caller checks
/// physical placement, target bodies and any continuing contracts.
#[cfg(feature = "sh4")]
pub fn verify_sh4_prefix(
    prefix: &[(u32, sh4::Instruction)],
    fpscr: sh4::FpscrState,
    table: SuperhTable<'_, sh4::Register>,
    sp: Option<u32>,
    memory: &Policy<'_>,
) -> Result<SuperhPrefix<sh4::Location>, SuperhError<sh4::SemanticError, sh4::Location>> {
    let shape = sh4_pattern(prefix, table)?;
    crate::superh::with_sh4_profile!(fpscr, bind(prefix, table, shape, sp, memory, &[], |_| {}))
}

/// Verify SHLL2 R0, MOV.L @(R0,Rm),Rn, JMP @Rn and its NOP, MOV #imm
/// or MOV register slot. R0, Rm, Rn and SP must be distinct. The slot may
/// replace the destination register but cannot write SP. Use a big-endian
/// table and supply every arm and direct callee. The result assumes the
/// entry facts of [SuperhTable], a stable map and normal completion.
#[cfg(feature = "sh2")]
pub fn verify_sh2_calls(
    prefix: &[(u32, sh2::Instruction)],
    table: SuperhTable<'_, sh2::Register>,
    arms: &[Arm<'_, sh2::Instruction, sh2::Location>],
    contract: &ArmContract<'_, sh2::Location>,
) -> Result<SuperhCalls<sh2::Location>, SuperhError<sh2::SemanticError, sh2::Location>> {
    let shape = sh2_pattern(prefix, table)?;
    verify::<sh2::Sh2>(prefix, table, shape, arms, contract)
}

/// Verify SHLL2 R0, MOV.L @(R0,Rm),Rn, JMP @Rn and its NOP, MOV #imm
/// or MOV register slot. R0, Rm, Rn and SP must be distinct. The slot may
/// replace the destination register but cannot write SP. Use a little-endian
/// table, primary general and floating banks, and the given PR/SZ profile
/// throughout. Supply every arm and direct callee. The result assumes the
/// entry facts of [SuperhTable], a stable map and normal completion.
#[cfg(feature = "sh4")]
pub fn verify_sh4_calls(
    prefix: &[(u32, sh4::Instruction)],
    fpscr: sh4::FpscrState,
    table: SuperhTable<'_, sh4::Register>,
    arms: &[Arm<'_, sh4::Instruction, sh4::Location>],
    contract: &ArmContract<'_, sh4::Location>,
) -> Result<SuperhCalls<sh4::Location>, SuperhError<sh4::SemanticError, sh4::Location>> {
    let shape = sh4_pattern(prefix, table)?;
    crate::superh::with_sh4_profile!(fpscr, verify(prefix, table, shape, arms, contract))
}
