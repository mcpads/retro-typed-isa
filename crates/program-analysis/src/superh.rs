//! Shared interpretation of SuperH address operands. Call alias analysis
//! and exact alignment checks use different arithmetic on the same terms.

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

pub(crate) fn sh2(m: sh2::MemoryLocation) -> Option<Address<sh2::Location>> {
    use sh2::{
        Addressing::*,
        Location::{Gbr, Register as Reg},
    };
    address!(m, Reg, Reg(sh2::Register::R0), Gbr)
}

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
