//! Big-endian, ordinary data memory. IBM Gekko and 750CL user manuals,
//! §§2.3.4, 4.5.6 and the instruction descriptions in chapter 12.
use super::{Error, MemoryProfile, Operand, collect};
use crate::{
    ByteSpan, RegisterAnalysis,
    alignment::check,
    profiles::powerpc::{BYTE_COUNT, effective},
};
use ::powerpc_gekko_750cl::{
    ImplicitState, Instruction, InstructionForm as F, Location as L, MemoryLocation, MemoryWidth,
    Operand as O, PairedSingleWidth, PowerPc750Cl, PowerPcGekko, QuantizationSource,
    SpecialPurposeRegister as Spr,
};

#[cfg(kani)]
mod proofs;

// GQRn[13:15] and [29:31] are the load and store types in IBM bit
// numbering. The two scale fields affect values, never byte counts.
fn quantized(
    source: QuantizationSource,
    width: PairedSingleWidth,
    read: impl Fn(&L) -> Option<u32>,
) -> Result<(u32, u32), Error> {
    let (q, shift) = match source {
        QuantizationSource::Load(q) => (q, 16),
        QuantizationSource::Store(q) => (q, 0),
    };
    let raw = read(&L::QuantizationRegister(q)).ok_or(Error::Unresolved)?;
    let n = match width {
        PairedSingleWidth::Single => 1,
        PairedSingleWidth::Pair => 2,
    };
    match (raw >> shift) & 7 {
        0 => Ok((4 * n, 4)),
        4 | 6 => Ok((n, 1)),
        5 | 7 => Ok((2 * n, 1)),
        _ => Err(Error::Unsupported),
    }
}

fn count(read: impl Fn(&L) -> Option<u32>) -> Result<u32, Error> {
    let raw = read(&L::SpecialPurposeRegister(Spr::Xer)).map(|x| x & 127);
    match (read(&BYTE_COUNT), raw) {
        (Some(a), Some(b)) if a != b => Err(Error::Unsupported),
        (Some(n), _) | (_, Some(n)) if n <= 127 => Ok(n),
        (None, None) => Err(Error::Unresolved),
        _ => Err(Error::Unsupported),
    }
}

// The destination range may wrap from r31 to r0. Even encoded RA=0
// is prohibited in that range (Gekko, LSWX, p. 12-113).
fn check_lswx(i: &Instruction, n: u32) -> Result<(), Error> {
    use O::GeneralRegister as R;
    let [R(d), R(a), R(b)] = i.operands() else {
        return Err(Error::Unsupported);
    };
    for r in [a, b] {
        let distance = (r.value() + 32 - d.value()) % 32;
        if 4 * u32::from(distance) < n {
            return Err(Error::Unsupported);
        }
    }
    Ok(())
}

fn string(address: u32, n: u32) -> Result<ByteSpan, Error> {
    let bytes = check(address, n, 1)?;
    // §2.3.4.3.8. An unaligned string must fit one page. An aligned
    // string can cross a page but cannot cross a segment.
    if bytes.first() >> 28 != bytes.last() >> 28 {
        return Err(Error::Unsupported);
    }
    if bytes.first() >> 12 != bytes.last() >> 12 && address & 3 != 0 {
        return Err(Error::Misaligned {
            address,
            alignment: 4,
        });
    }
    Ok(bytes)
}

fn data(
    i: &Instruction,
    m: MemoryLocation,
    read: impl Fn(&L) -> Option<u32> + Copy,
) -> Result<Option<ByteSpan>, Error> {
    use F::*;
    let address = || {
        effective(m.address, |l| read(l).into())
            .constant()
            .ok_or(Error::Unresolved)
    };
    let bytes = match m.width {
        MemoryWidth::Known(n) => {
            let alignment = match i.form() {
                Lbz | Lbzu | Lbzx | Lbzux | Lha | Lhau | Lhax | Lhaux | Lhz | Lhzu | Lhzx
                | Lhzux | Lhbrx | Lwz | Lwzu | Lwzx | Lwzux | Lwbrx | Stb | Stbu | Stbx | Stbux
                | Sth | Sthu | Sthx | Sthux | Sthbrx | Stw | Stwu | Stwx | Stwux | Stwbrx => 1,
                Lwarx | Stwcx_ | Lfs | Lfsu | Lfsx | Lfsux | Lfd | Lfdu | Lfdx | Lfdux | Stfs
                | Stfsu | Stfsx | Stfsux | Stfd | Stfdu | Stfdx | Stfdux | Stfiwx => 4,
                // ECIWX and ECOWX access an external space through EAR.
                _ => return Err(Error::Unsupported),
            };
            check(address()?, n.into(), alignment)?
        }
        MemoryWidth::Quantized { source, width } => {
            let (n, alignment) = quantized(source, width, read)?;
            check(address()?, n, alignment)?
        }
        MemoryWidth::Sequence(n) if matches!(i.form(), Lmw | Stmw) => {
            check(address()?, n.into(), 4)?
        }
        MemoryWidth::Sequence(n) if matches!(i.form(), Lswi | Stswi) => {
            string(address()?, n.into())?
        }
        MemoryWidth::Sequence(_) => return Err(Error::Unsupported),
        MemoryWidth::XerSelectedSequence => {
            let n = count(read)?;
            if n == 0 {
                return Ok(None);
            }
            if i.form() == Lswx {
                check_lswx(i, n)?;
            }
            string(address()?, n)?
        }
        MemoryWidth::CacheBlock
            if matches!(
                m.address,
                ::powerpc_gekko_750cl::MemoryAddress::EvictedCacheBlock { .. }
            ) =>
        {
            return Err(Error::Unresolved);
        }
        MemoryWidth::CacheBlock if matches!(i.form(), Dcbz | DcbzL) => {
            check(address()? & !31, 32, 32)?
        }
        MemoryWidth::CacheBlock => return Err(Error::Unsupported),
    };
    Ok(Some(bytes))
}

fn changes_mapping(i: &Instruction) -> bool {
    use F::*;
    match i.form() {
        Mtmsr | Rfi | Sc | Tw | Twi | Mtsr | Mtsrin | Tlbie | Tlbsync => true,
        Mtspr => {
            let [O::SpecialPurposeRegister(s), _] = i.operands() else {
                return true;
            };
            // SDR1, both BAT banks, and implementation-specific cache,
            // write-gather and DMA controls invalidate a fixed map.
            matches!(s.selector(), 528..=543 | 560..=575)
                || matches!(
                    s,
                    Spr::StorageDescription
                        | Spr::ExternalAccess
                        | Spr::HardwareImplementation0
                        | Spr::HardwareImplementation1
                        | Spr::HardwareImplementation2
                        | Spr::HardwareImplementation4
                        | Spr::WritePipeAddress
                        | Spr::DmaUpper
                        | Spr::DmaLower
                        | Spr::L2CacheControl
                        | Spr::ThermalDataCacheLower
                        | Spr::ThermalDataCacheUpper
                )
        }
        _ => false,
    }
}

macro_rules! memory {
    ($profile:ty) => {
        impl MemoryProfile for $profile {
            fn changes_mapping(i: &Instruction) -> bool {
                changes_mapping(i)
            }

            fn operands_with<'a>(
                a: &'a RegisterAnalysis<Self>,
                index: usize,
                read: impl Fn(&L) -> Option<u32> + Copy,
            ) -> Option<Vec<Operand<'a, L>>> {
                let item = a.graph().facts().instructions().get(index)?;
                let i = a.retained_instruction(index)?;
                Some(collect(&item.semantics.location_accesses, |source| {
                    match source.location {
                        L::Memory(m) => data(i, m, read).transpose().map(|r| r.map(|b| (b, None))),
                        // Invalidation has no data operand. Keep the
                        // existing rejection of cache-control operations
                        // outside the block-zero contract, exactly once.
                        L::Implicit(ImplicitState::Cache)
                            if matches!(i.form(), F::Dcbi | F::Icbi)
                                && source.kind == typed_isa_core::AccessKind::Write =>
                        {
                            Some(Err(Error::Unsupported))
                        }
                        // A write to DMA_L can start a transfer. The SPR
                        // address and length alone cannot bound that traffic.
                        L::SpecialPurposeRegister(Spr::DmaLower) if i.form() == F::Mtspr => {
                            Some(Err(Error::Unsupported))
                        }
                        _ => None,
                    }
                }))
            }
        }
    };
}

memory!(PowerPcGekko);
memory!(PowerPc750Cl);
