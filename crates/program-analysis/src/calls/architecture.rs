//! The two explicit word-stack conventions. Access kinds, widths, alias
//! relations, control edges and load hazards still come from the profiles.

use crate::{RegisterProfile, RegisterValues};
use Action::*;
use Address::*;
use psx_r3000a as p;
use sh2 as h;

pub(super) enum Action<L> {
    Adjust(i32),
    Restore(L),
    Push(L),
    Pop(L),
    Word(L),
    Part,
}

pub(super) enum Address {
    Stack { displacement: i32, width: u8 },
    Alias,
    Other,
}

pub(super) trait Machine:
    RegisterProfile<CodeLocation = u32, AnalysisPoint = u32, Location: Copy>
{
    const SP: Self::Location;
    const LINK: Self::Location;
    const WIDTH: u32;
    fn registers() -> Vec<Self::Location>;
    fn is_call(i: &Self::Instruction) -> bool;
    fn call_register(i: &Self::Instruction) -> Option<Self::Location>;
    fn is_return(i: &Self::Instruction) -> bool;
    fn frame(i: &Self::Instruction) -> Option<Action<Self::Location>>;
    fn memory(l: &Self::Location, values: &RegisterValues<Self::Location>) -> Option<Address>;
    fn literal(_: &Self::Instruction, _: u32) -> Option<(Self::Location, u32)> {
        None
    }
    fn unsigned_load(_: &Self::Instruction) -> Option<(Self::Location, u32)> {
        None
    }

    fn status(_: Self::Location) -> bool {
        false
    }
}

impl Machine for p::PsxR3000A {
    const SP: p::Location = p::Location::Gpr(p::Register::SP);
    const LINK: p::Location = p::Location::Gpr(p::Register::RA);
    const WIDTH: u32 = 4;

    fn registers() -> Vec<p::Location> {
        use p::Location::*;
        (0..32)
            .map(|i| Gpr(p::Register::new(i).unwrap()))
            .chain([Hi, Lo])
            .collect()
    }
    fn is_call(i: &p::Instruction) -> bool {
        matches!(i, p::Instruction::Jal { .. })
    }
    fn call_register(i: &p::Instruction) -> Option<p::Location> {
        match *i {
            p::Instruction::Jalr {
                rs,
                rd: p::Register::RA,
            } if rs != p::Register::RA => Some(p::Location::Gpr(rs)),
            _ => None,
        }
    }
    fn is_return(i: &p::Instruction) -> bool {
        matches!(
            i,
            p::Instruction::Jr {
                rs: p::Register::RA
            }
        )
    }

    fn frame(i: &p::Instruction) -> Option<Action<p::Location>> {
        use p::{Instruction::*, Location::Gpr, Register as R};
        Some(match *i {
            Addiu {
                rt: R::SP,
                rs: R::SP,
                immediate,
            } => Adjust(i32::from(immediate)),
            Sw {
                rt, base: R::SP, ..
            } => Word(Gpr(rt)),
            Lw {
                rt, base: R::SP, ..
            } if rt != R::SP => Word(Gpr(rt)),
            Lbu {
                rt, base: R::SP, ..
            }
            | Lb {
                rt, base: R::SP, ..
            }
            | Lhu {
                rt, base: R::SP, ..
            }
            | Lh {
                rt, base: R::SP, ..
            } if rt != R::SP => Part,
            Sb { base: R::SP, .. } | Sh { base: R::SP, .. } => Part,
            _ => return None,
        })
    }

    fn memory(l: &p::Location, values: &RegisterValues<p::Location>) -> Option<Address> {
        let p::Location::Memory(m) = l else {
            return None;
        };
        let base = p::Location::Gpr(m.base);
        Some(if base == Self::SP && !m.merge {
            Stack {
                displacement: i32::from(m.displacement),
                width: m.byte_len,
            }
        } else if values.get(&base).offset_from(&Self::SP).is_some() {
            Alias
        } else {
            Other
        })
    }

    fn unsigned_load(i: &p::Instruction) -> Option<(p::Location, u32)> {
        let (rt, max) = match *i {
            p::Instruction::Lbu { rt, .. } => (rt, u32::from(u8::MAX)),
            p::Instruction::Lhu { rt, .. } => (rt, u32::from(u16::MAX)),
            _ => return None,
        };
        (rt != p::Register::ZERO).then_some((p::Location::Gpr(rt), max))
    }
}

impl Machine for h::Sh2 {
    const SP: h::Location = h::Location::Register(h::Register::R15);
    const LINK: h::Location = h::Location::Pr;
    const WIDTH: u32 = 2;

    fn registers() -> Vec<h::Location> {
        use h::Location::*;
        (0..16)
            .map(|i| Register(h::Register::new(i).unwrap()))
            .chain([Pr, Sr, Gbr, Vbr, Mach, Macl])
            .collect()
    }
    fn is_call(i: &h::Instruction) -> bool {
        matches!(i, h::Instruction::Bsr { .. })
    }
    fn call_register(i: &h::Instruction) -> Option<h::Location> {
        match *i {
            h::Instruction::Jsr { rm } => Some(h::Location::Register(rm)),
            _ => None,
        }
    }
    fn literal(i: &h::Instruction, pc: u32) -> Option<(h::Location, u32)> {
        match *i {
            h::Instruction::MovLPcRel { rn, .. } => {
                Some((h::Location::Register(rn), i.literal_pool_address(pc)?))
            }
            _ => None,
        }
    }
    fn is_return(i: &h::Instruction) -> bool {
        matches!(i, h::Instruction::Rts)
    }
    fn frame(i: &h::Instruction) -> Option<Action<h::Location>> {
        use h::{Instruction::*, Location::*, Register as R};
        Some(match *i {
            AddImm { rn: R::R15, imm } => Adjust(i32::from(imm)),
            MovReg { rm, rn: R::R15 } => Restore(Register(rm)),
            MovLStore { rm, .. } => Word(Register(rm)),
            MovLLoad { rn, .. } if rn != R::R15 => Word(Register(rn)),
            MovLStorePreDec { rm, rn: R::R15 } if rm != R::R15 => Push(Register(rm)),
            MovLLoadPostInc { rm: R::R15, rn } if rn != R::R15 => Pop(Register(rn)),
            StsLPr { rn: R::R15 } => Push(Pr),
            LdsLPr { rm: R::R15 } => Pop(Pr),
            StcLSr { rn: R::R15 } => Push(Sr),
            LdcLSr { rm: R::R15 } => Pop(Sr),
            _ => return None,
        })
    }
    fn status(l: h::Location) -> bool {
        l == h::Location::Sr
    }
    fn memory(l: &h::Location, values: &RegisterValues<h::Location>) -> Option<Address> {
        use h::{Addressing::*, Location as L, Register as R};
        let L::Memory(m) = l else { return None };
        let alias = |r| values.get(&L::Register(r)).offset_from(&Self::SP).is_some();
        Some(match m.addressing {
            PreDecrement(R::R15) | PostIncrement(R::R15) => Stack {
                displacement: 0,
                width: m.byte_len,
            },
            Register(r) if alias(r) => {
                let base = values.get(&L::Register(r)).offset_from(&Self::SP);
                let sp = values.get(&Self::SP).offset_from(&Self::SP);
                match base.zip(sp).and_then(|(a, b)| a.checked_sub(b)) {
                    Some(displacement) => Stack {
                        displacement,
                        width: m.byte_len,
                    },
                    None => Alias,
                }
            }
            PreDecrement(r) | PostIncrement(r) | Displacement { base: r, .. } if alias(r) => Alias,
            IndexedR0(r) if alias(r) || alias(R::R0) => Alias,
            GbrIndexedR0 if alias(R::R0) => Alias,
            ExceptionFrame => Alias,
            _ => Other,
        })
    }
}
