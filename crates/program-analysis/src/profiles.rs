//! Register-only transfer rules. The ISA remains the owner of reads/writes.
//! Sources: IDT R30xx Software Reference Manual, Hitachi SH-1/SH-2 Programming
//! Manual, WDC W65C816S data sheet and NEC V-series User's Manual.
use super::RegisterProfile;
use psx_r3000a as p;
use sh2 as h;
use v30 as v;
use w65c816 as w;

/// Identify a pending integer GPR after a normally completing PSX load or
/// coprocessor read. This excludes coprocessor-internal latency and GPR zero.
/// See the CPU Specifications "Caution - Load Delay" sections at
/// <https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/>.
pub fn pending_load(i: &p::Instruction) -> Option<p::Register> {
    use p::Instruction::*;
    let r = match *i {
        Lb { rt, .. }
        | Lbu { rt, .. }
        | Lh { rt, .. }
        | Lhu { rt, .. }
        | Lw { rt, .. }
        | Lwl { rt, .. }
        | Lwr { rt, .. }
        | Mfc0 { rt, .. }
        | Mfc2 { rt, .. }
        | Cfc2 { rt, .. } => rt,
        _ => return None,
    };
    (r != p::Register::ZERO).then_some(r)
}

impl RegisterProfile for p::PsxR3000A {
    fn tracks(l: &p::Location) -> bool {
        matches!(l, p::Location::Gpr(_) | p::Location::Hi | p::Location::Lo)
    }
    fn initial(l: &p::Location) -> Option<u32> {
        (*l == p::Location::Gpr(p::Register::ZERO)).then_some(0)
    }
    fn slot(i: &p::Instruction, _: &u32) -> bool {
        !i.has_delay_slot()
    }
    fn delayed(i: &p::Instruction) -> Option<p::Location> {
        pending_load(i).map(p::Location::Gpr)
    }
    fn constant(
        i: &p::Instruction,
        pc: &u32,
        _: &p::Location,
        read: impl Fn(&p::Location) -> Option<u32>,
    ) -> Option<u32> {
        use p::{Instruction::*, Location::Gpr, Register as R};
        let reg = |r| if r == R::ZERO { Some(0) } else { read(&Gpr(r)) };
        Some(match *i {
            Lui { immediate, .. } => u32::from(immediate) << 16,
            Ori { rs, immediate, .. } => reg(rs)? | u32::from(immediate),
            Addiu { rs, immediate, .. } => reg(rs)?.wrapping_add_signed(i32::from(immediate)),
            Addu { rs, rt, .. } => reg(rs)?.wrapping_add(reg(rt)?),
            Sll { rt, shift, .. } => reg(rt)?.checked_shl(u32::from(shift))?,
            Jal { .. } | Jalr { .. } => pc.wrapping_add(8),
            _ => return None,
        })
    }
}

impl RegisterProfile for h::Sh2 {
    fn tracks(l: &h::Location) -> bool {
        !matches!(l, h::Location::Memory(_))
    }
    fn slot(i: &h::Instruction, pc: &u32) -> bool {
        // A PC-relative operand in a slot uses the transfer's destination.
        !i.is_illegal_delay_slot() && i.literal_pool_address(*pc).is_none()
    }
    fn constant(
        i: &h::Instruction,
        pc: &u32,
        _: &h::Location,
        read: impl Fn(&h::Location) -> Option<u32>,
    ) -> Option<u32> {
        use h::{Instruction::*, Location::*};
        match *i {
            MovImm { imm, .. } => Some(i32::from(imm) as u32),
            MovReg { rm, .. } | LdsPr { rm } => read(&Register(rm)),
            StsPr { .. } => read(&Pr),
            AddImm { rn, imm } => Some(read(&Register(rn))?.wrapping_add_signed(i32::from(imm))),
            Mova { .. } => i.literal_pool_address(*pc),
            Bsr { .. } | Bsrf { .. } | Jsr { .. } => Some(pc.wrapping_add(4)),
            _ => None,
        }
    }
}

impl RegisterProfile for v::V30 {
    fn tracks(l: &v::Location) -> bool {
        use v::Location::*;
        matches!(
            l,
            Register16(_) | Register8(_) | SegmentRegister(_) | Flags | Flag(_)
        )
    }
    fn constant(
        i: &v::Instruction,
        _: &v::AnalysisPoint,
        l: &v::Location,
        read: impl Fn(&v::Location) -> Option<u32>,
    ) -> Option<u32> {
        use v::{Instruction::Mov, Location::*, Operand::*};
        match (i, l) {
            (
                Mov {
                    dest: Reg16(_),
                    src: Imm16(n),
                },
                Register16(_),
            ) => Some(u32::from(*n)),
            (
                Mov {
                    dest: Reg8(_),
                    src: Imm8(n),
                },
                Register8(_),
            ) => Some(u32::from(*n)),
            (
                Mov {
                    dest: Reg16(_),
                    src: Reg16(r),
                },
                Register16(_),
            ) => read(&Register16(*r)),
            (
                Mov {
                    dest: Reg8(_),
                    src: Reg8(r),
                },
                Register8(_),
            ) => read(&Register8(*r)),
            _ => None,
        }
    }
}

macro_rules! native {
    ($cpu:ty) => {
        impl RegisterProfile for $cpu {
            fn tracks(l: &w::Location) -> bool {
                !matches!(l, w::Location::Memory(_))
            }
            fn constant(
                i: &w::Instruction,
                _: &w::AnalysisPoint,
                l: &w::Location,
                read: impl Fn(&w::Location) -> Option<u32>,
            ) -> Option<u32> {
                use w::{
                    AddressingMode::Immediate, Location::Register, Mnemonic::*, Operand,
                    RegisterLocation::*, Width::Eight,
                };
                match (i.mnemonic, i.mode, l) {
                    (Lda | Ldx | Ldy, Immediate, Register(Accumulator(_) | X(_) | Y(_))) => {
                        match i.operand {
                            Operand::Byte(n) => Some(u32::from(n)),
                            Operand::Word(n) => Some(u32::from(n)),
                            _ => None,
                        }
                    }
                    (Inx | Iny | Dex | Dey, _, Register(X(width) | Y(width))) => {
                        let mask = if *width == Eight { 0xff } else { 0xffff };
                        let step = if matches!(i.mnemonic, Inx | Iny) {
                            1
                        } else {
                            -1
                        };
                        Some(read(l)?.wrapping_add_signed(step) & mask)
                    }
                    _ => None,
                }
            }
        }
    };
}
native!(w::W65C816M8X8);
native!(w::W65C816M8X16);
native!(w::W65C816M16X8);
native!(w::W65C816M16X16);
