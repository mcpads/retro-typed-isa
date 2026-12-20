//! Shared interpretation of SuperH address operands. Call alias analysis
//! and exact alignment checks use different arithmetic on the same terms.

/// One ordered fragment with no wrap, gaps or PC-relative wraparound.
#[cfg(feature = "sh2")]
pub(crate) fn sh2_text(code: &[(u32, sh2::Instruction)]) -> Option<crate::ByteSpan> {
    let start = code.first()?.0;
    let span = crate::ByteSpan::new(start, u32::try_from(code.len()).ok()?.checked_mul(2)?)?;
    if !start.is_multiple_of(2)
        || code
            .windows(2)
            .any(|w| w[0].0.checked_add(2) != Some(w[1].0))
    {
        return None;
    }
    for (pc, op) in code {
        sh2::encode_word(op).ok()?;
        if op
            .literal_pool_address(*pc)
            .is_some_and(|address| address < *pc)
        {
            return None;
        }
    }
    Some(span)
}

#[derive(Clone, Copy)]
pub(crate) enum Address<L> {
    Base(L, i32),
    Sum(L, L),
    Literal(u32),
}

use Address::*;

// Both profiles expose byte displacements. Only SH-4 selects a physical
// register bank, including for the implicit index.
macro_rules! address {
    ($m:ident, $reg:ident, $r0:expr, $gbr:expr) => {
        Some(match $m.addressing {
            Register(r) | PostIncrement(r) => Base($reg(r), 0),
            PreDecrement(r) => Base($reg(r), -i32::from($m.byte_len)),
            Displacement { base, displacement } => Base($reg(base), i32::from(displacement)),
            GbrDisplacement(d) => Base($gbr, i32::from(d)),
            IndexedR0(r) => Sum($reg(r), $r0),
            GbrIndexedR0 => Sum($gbr, $r0),
            PcRelative(a) => Literal(a),
            ExceptionFrame => return None,
        })
    };
}

#[cfg(feature = "sh2")]
pub(crate) fn sh2(m: sh2::MemoryLocation) -> Option<Address<sh2::Location>> {
    use sh2::{
        Addressing::*,
        Location::{Gbr, Register as Reg},
    };
    address!(m, Reg, Reg(sh2::Register::R0), Gbr)
}

#[cfg(feature = "sh4")]
pub(crate) fn sh4(
    m: sh4::MemoryLocation,
    r0: sh4::GeneralRegisterLocation,
) -> Option<Address<sh4::Location>> {
    use sh4::{
        Addressing::*,
        Location::{Gbr, General},
    };
    address!(m, General, General(r0), Gbr)
}
