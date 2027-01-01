//! Shared interpretation of SuperH address operands. Call alias analysis
//! and exact alignment checks use different arithmetic on the same terms.

use crate::{
    RegisterAnalysis,
    alignment::{Error, check},
    memory::{MemoryProfile, Operand},
};
use typed_isa_core::LocationAccess;

// Select the same primary-bank CPU for standalone and closed checks.
// FpscrState carries both PR and SZ, including the PR=SZ=1 combination.
#[cfg(feature = "sh4-core")]
macro_rules! with_sh4_profile {
    ($mode:ident, $run:ident($($arg:expr),* $(,)?)) => {{
        use sh4::{FpuPrecision as P, FpuTransferSize as T};
        match ($mode.precision(), $mode.transfer_size()) {
            (P::Single, T::Single) => $run::<sh4::Sh4Pr0Sz0>($($arg),*),
            (P::Single, T::Pair) => $run::<sh4::Sh4Pr0Sz1>($($arg),*),
            (P::Double, T::Single) => $run::<sh4::Sh4Pr1Sz0>($($arg),*),
            (P::Double, T::Pair) => $run::<sh4::Sh4Pr1Sz1>($($arg),*),
        }
    }};
}
#[cfg(feature = "sh4-core")]
pub(crate) use with_sh4_profile;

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
    ($m:ident, $reg:ident, $r0:expr, $gbr:expr $(, $extra:pat => $value:expr)*) => {
        Some(match $m.addressing {
            Register(r) | PostIncrement(r) => Base($reg(r), 0),
            PreDecrement(r) => Base($reg(r), -i32::from($m.byte_len)),
            Displacement { base, displacement } => Base($reg(base), i32::from(displacement)),
            GbrDisplacement(d) => Base($gbr, i32::from(d)),
            IndexedR0(r) => Sum($reg(r), $r0),
            GbrIndexedR0 => Sum($gbr, $r0),
            PcRelative(a) => Literal(a),
            ExceptionFrame => return None,
            $($extra => $value,)*
        })
    };
}

#[cfg(feature = "sh2-core")]
pub(crate) fn sh2(m: sh2::MemoryLocation) -> Option<Address<sh2::Location>> {
    use sh2::{
        Addressing::*,
        Location::{Gbr, Register as Reg},
    };
    address!(m, Reg, Reg(sh2::Register::R0), Gbr,
        ExceptionReturnFrame => return None,
        TrapVector(imm) => Base(sh2::Location::Vbr, 4 * i32::from(imm)))
}

#[cfg(feature = "sh4-core")]
pub(crate) fn sh4(
    m: sh4::MemoryLocation,
    r0: sh4::GeneralRegisterLocation,
) -> Option<Address<sh4::Location>> {
    use sh4::{
        Addressing::*,
        Location::{Gbr, General},
    };
    address!(m, General, General(r0), Gbr,
        CacheBlock(_) | EvictedCacheBlock(_) | StoreQueueDestination(_) => return None)
}

// For writeback only. The two memory reads already have distinct
// entry-relative addresses in the CPU's symbolic facts.
macro_rules! shared_mac {
    ($op:expr) => {
        matches!($op, I::MacW { rm, rn } | I::MacL { rm, rn } if rm == rn)
    };
}

fn address_and_width<L>(
    pc: u32,
    expr: Option<Address<L>>,
    len: u8,
    read: &impl Fn(L) -> Option<u32>,
) -> Result<(u32, u32), Error> {
    if !matches!(len, 1 | 2 | 4 | 8) {
        return Err(Error::Unsupported);
    }
    let get = |l| read(l).ok_or(Error::Unresolved);
    let address = match expr.ok_or(Error::Unsupported)? {
        Base(r, d) => get(r)?.checked_add_signed(d),
        Sum(a, b) => get(a)?.checked_add(get(b)?),
        Literal(a) => (a >= pc).then_some(a),
    }
    .ok_or(Error::Overflow)?;
    Ok((address, u32::from(len)))
}

fn operands<L>(
    accesses: &[LocationAccess<L>],
    resolve: impl Fn(&L) -> Option<Result<(u32, u32), Error>>,
) -> impl Iterator<Item = Operand<'_, L>> {
    accesses.iter().filter_map(move |source| {
        let access = resolve(&source.location)?;
        Some(Operand {
            source,
            bytes: access.and_then(|(addr, width)| check(addr, width, width)),
        })
    })
}

#[cfg(feature = "sh2-core")]
pub(crate) fn sh2_operands(
    pc: u32,
    accesses: &[LocationAccess<sh2::Location>],
    read: impl Fn(sh2::Location) -> Option<u32>,
) -> impl Iterator<Item = Operand<'_, sh2::Location>> {
    use sh2::Location as L;
    operands(accesses, move |l| match *l {
        L::Memory(m) => Some(address_and_width(pc, sh2(m), m.byte_len, &read)),
        _ => None,
    })
}

#[cfg(feature = "sh4-core")]
pub(crate) fn sh4_operands(
    at: sh4::AnalysisPoint,
    accesses: &[LocationAccess<sh4::Location>],
    read: impl Fn(sh4::Location) -> Option<u32>,
) -> impl Iterator<Item = Operand<'_, sh4::Location>> {
    use sh4::{GeneralRegisterLocation as G, Location as L};
    let known = move |l| match l {
        L::General(G::CurrentUnknown(_) | G::OppositeUnknown(_)) => None,
        _ => read(l),
    };
    let r0 = at.general_register(sh4::Register::R0);
    operands(accesses, move |l| match *l {
        L::CacheLine(_) => Some(Err(Error::Unsupported)),
        L::Memory(m) => Some(address_and_width(
            at.location,
            sh4(m, r0),
            m.byte_len,
            &known,
        )),
        _ => None,
    })
}

macro_rules! profile {
    ($cpu:ty, $resolve:ident) => {
        impl MemoryProfile for $cpu {
            fn operands_with<'a>(
                a: &'a RegisterAnalysis<Self>,
                index: usize,
                read: impl Fn(&Self::Location) -> Option<u32> + Copy,
            ) -> Option<Vec<Operand<'a, Self::Location>>> {
                let item = a.graph().facts().instructions().get(index)?;
                Some(
                    $resolve(item.point, &item.semantics.location_accesses, |r| read(&r)).collect(),
                )
            }
        }
    };
}

#[cfg(feature = "sh2-core")]
profile!(sh2::Sh2, sh2_operands);
#[cfg(feature = "sh4-core")]
profile!(sh4::Sh4Pr0Sz0, sh4_operands);
#[cfg(feature = "sh4-core")]
profile!(sh4::Sh4Pr0Sz1, sh4_operands);
#[cfg(feature = "sh4-core")]
profile!(sh4::Sh4Pr1Sz0, sh4_operands);
#[cfg(feature = "sh4-core")]
profile!(sh4::Sh4Pr1Sz1, sh4_operands);

// MOV @Rm+,Rn suppresses increment when the transfer replaces the
// pointer itself. All other updates use the width and the physical
// address register that the CPU profile selected, including FMOV pairs.
macro_rules! update {
    ($isa:ident, $cpu:ty, $op:expr, $at:expr, $base:expr) => {{
        use $isa::{Addressing, Instruction as I, Location::Memory};
        if matches!(
            $op,
            I::MovBLoadPostInc { rm, rn }
                | I::MovWLoadPostInc { rm, rn }
                | I::MovLLoadPostInc { rm, rn } if rm == rn
        ) {
            return None;
        }
        let facts = <$cpu as typed_isa_core::StaticSemantics>::semantics($op, $at).ok()?;
        facts.location_accesses.iter().find_map(|a| {
            let Memory(m) = a.location else { return None };
            let n = i32::from(m.byte_len);
            match m.addressing {
                Addressing::PreDecrement(r) if r == $base => Some(-n),
                Addressing::PostIncrement(r) if r == $base => {
                    Some(if shared_mac!($op) { 2 * n } else { n })
                }
                _ => None,
            }
        })
    }};
}

#[cfg(feature = "sh2-core")]
pub(crate) fn sh2_update(op: &sh2::Instruction, pc: &u32, r: sh2::Register) -> Option<i32> {
    update!(sh2, sh2::Sh2, op, pc, r)
}

#[cfg(feature = "sh4-core")]
pub(crate) fn sh4_update<P>(
    op: &sh4::Instruction,
    at: &sh4::AnalysisPoint,
    r: sh4::GeneralRegisterLocation,
) -> Option<i32>
where
    P: sh4::Sh4Profile<CodeLocation = u32>
        + typed_isa_core::StaticSemantics<
            AnalysisPoint = sh4::AnalysisPoint,
            Location = sh4::Location,
        >,
{
    update!(sh4, P, op, at, r)
}
