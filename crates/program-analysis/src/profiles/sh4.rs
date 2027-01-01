//! Hitachi SH-4 Software Manual, data transfer, arithmetic and branch
//! instructions. Memory and floating-point arithmetic stay unknown.
use crate::{RegisterProfile, RegisterValue};
use ::sh4::{
    AnalysisPoint, FloatLaneBank, GeneralRegisterLocation, Instruction, Location, Register,
};
use RegisterValue::{Constant, Unknown};

fn tracked(l: &Location) -> bool {
    use Location::*;
    matches!(
        l,
        General(GeneralRegisterLocation::Primary(_) | GeneralRegisterLocation::Banked(_))
            | Gbr
            | Vbr
            | Pr
            | Mach
            | Macl
            | Fpul
            | Sr
            | SrField(_)
            | Fpscr
            | FpscrField(_)
            | FloatLane {
                bank: FloatLaneBank::Primary | FloatLaneBank::Extended,
                index: 0..=15
            }
    )
}

fn fold<P>(
    i: &Instruction,
    at: &AnalysisPoint,
    dest: &Location,
    read: impl Fn(&Location) -> RegisterValue<Location>,
) -> RegisterValue<Location>
where
    P: ::sh4::Sh4Profile<CodeLocation = u32>
        + typed_isa_core::StaticSemantics<AnalysisPoint = AnalysisPoint, Location = Location>,
{
    use Instruction::*;
    let reg = |r| read(&Location::General(at.general_register(r)));
    match *i {
        Bsr { .. } | Bsrf { .. } | Jsr { .. } if *dest == Location::Pr => {
            Constant(at.location.wrapping_add(4))
        }
        LdsPr { rm } | LdsFpul { rm } => reg(rm),
        LdcGbr { rm } => reg(rm),
        StcGbr { .. } => read(&Location::Gbr),
        StsPr { .. } => read(&Location::Pr),
        StsFpul { .. } => read(&Location::Fpul),
        Fldi0 { .. } => Constant(0),
        Fldi1 { .. } => Constant(1.0f32.to_bits()),
        Shll { rn } | Shal { rn } if *dest == Location::SrField(sh4::SrField::T) => {
            reg(rn).right(31)
        }
        _ if *dest == Location::SrField(sh4::SrField::T) => {
            super::compare_flags::sh4_t(i, |r| reg(r).constant()).into()
        }
        _ if !matches!(dest, Location::General(_)) => Unknown,
        MovImm { imm, .. } => Constant(i32::from(imm) as u32),
        MovReg { rm, .. } => reg(rm),
        AddImm { rn, imm } => reg(rn).add_signed(i32::from(imm)),
        Add { rn, rm } => reg(rn).plus(reg(rm)),
        ExtsB { rm, .. } => reg(rm).signed_byte(),
        ExtsW { rm, .. } => reg(rm).signed_halfword(),
        ExtuB { rm, .. } => reg(rm).masked(0xff),
        ExtuW { rm, .. } => reg(rm).masked(0xffff),
        AndImm { imm } => reg(Register::R0).masked(u32::from(imm)),
        And { rn, rm } => reg(rn).and(reg(rm)),
        Shll { rn } | Shal { rn } => reg(rn).left(1),
        Shll2 { rn } => reg(rn).left(2),
        Shll8 { rn } => reg(rn).left(8),
        Shll16 { rn } => reg(rn).left(16),
        Shlr { rn } => reg(rn).right(1),
        Shlr2 { rn } => reg(rn).right(2),
        Shlr8 { rn } => reg(rn).right(8),
        Shlr16 { rn } => reg(rn).right(16),
        Mova { .. } => i.literal_pool_address(at.location).into(),
        _ => match *dest {
            Location::General(r) => crate::superh::sh4_update::<P>(i, at, r)
                .map_or(Unknown, |delta| read(dest).add_signed(delta)),
            _ => Unknown,
        },
    }
}

macro_rules! profile {
    ($cpu:ty) => {
        impl RegisterProfile for $cpu {
            inline_encoding!();

            const RETAIN_INSTRUCTIONS: bool = true;
            fn tracks(l: &Location) -> bool {
                tracked(l)
            }
            fn slot(i: &Instruction, _: &AnalysisPoint) -> bool {
                !i.is_illegal_delay_slot()
            }
            fn literal(
                i: &Instruction,
                point: &AnalysisPoint,
                _: &typed_isa_core::ProfileSemantics<Self>,
                pool: &std::collections::BTreeMap<u32, [u8; 4]>,
            ) -> Option<(Location, u32)> {
                let addr = i.literal_pool_address(point.location)?;
                let word = u32::from_le_bytes(*pool.get(&(addr & !3))?);
                let (rn, value) = match *i {
                    Instruction::MovLPcRel { rn, .. } => (rn, word),
                    Instruction::MovWPcRel { rn, .. } => {
                        (rn, i32::from((word >> ((addr & 2) * 8)) as i16) as u32)
                    }
                    _ => return None,
                };
                Some((Location::General(point.general_register(rn)), value))
            }
            fn entry_base(l: &Location) -> bool {
                matches!(l, Location::General(_)) && tracked(l)
            }
            fn accepts_input(_: &AnalysisPoint, l: &Location, _: u32) -> bool {
                Self::entry_base(l) || *l == Location::Gbr
            }
            fn constant(
                i: &Instruction,
                at: &AnalysisPoint,
                dest: &Location,
                read: impl Fn(&Location) -> Option<u32>,
            ) -> Option<u32> {
                fold::<Self>(i, at, dest, |r| read(r).into()).constant()
            }
            fn result_mask(
                i: &Instruction,
                at: &AnalysisPoint,
                _: &Location,
                read: impl Fn(&Location) -> Option<u32>,
            ) -> Option<u32> {
                let reg = |r| read(&Location::General(at.general_register(r)));
                match *i {
                    Instruction::AndImm { imm } => Some(u32::from(imm)),
                    Instruction::And { rn, rm } => reg(rn).or_else(|| reg(rm)),
                    _ => None,
                }
            }
            fn value(
                i: &Instruction,
                at: &AnalysisPoint,
                dest: &Location,
                read: impl Fn(&Location) -> RegisterValue<Location>,
            ) -> RegisterValue<Location> {
                fold::<Self>(i, at, dest, read)
            }
        }
    };
}
profile!(::sh4::Sh4Pr0Sz0);
profile!(::sh4::Sh4Pr0Sz1);
profile!(::sh4::Sh4Pr1Sz0);
profile!(::sh4::Sh4Pr1Sz1);
