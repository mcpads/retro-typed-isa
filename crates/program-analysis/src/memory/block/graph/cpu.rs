//! Entry operands and exit projections. Use the block constructor for
//! counter conventions, addresses and the complete set of legal exits.
use super::{Block, Exit, MemoryProfile};
use crate::alignment::Error;
use typed_isa_core::AccessKind::{self, Read, Write};

pub trait Model: MemoryProfile {
    fn block(
        ins: &Self::Instruction,
        at: &Self::AnalysisPoint,
        read: impl Fn(&Self::Location) -> Option<u32> + Copy,
    ) -> Result<Option<Block>, (AccessKind, Error)>;

    fn project(exit: Exit, dest: &Self::Location) -> Option<u32>;
}

#[cfg(feature = "z80")]
impl Model for z80::Z80 {
    fn block(
        op: &z80::Instruction,
        _: &u16,
        read: impl Fn(&z80::Location) -> Option<u32> + Copy,
    ) -> Result<Option<Block>, (AccessKind, Error)> {
        use crate::{memory::block::Z80Entry, profiles::z80::pair};
        use z80::{
            Instruction::*,
            Register16::{Bc, De, Hl},
        };
        if !matches!(op, Ldir | Lddr | Cpir | Cpdr) {
            return Ok(None);
        }
        let entry = Z80Entry {
            hl: pair(Hl, read).ok_or((Read, Error::Unresolved))?,
            de: pair(De, read),
            bc: pair(Bc, read).ok_or((Read, Error::Unresolved))?,
        };
        Block::z80(op, entry).map(Some).map_err(|e| (Write, e))
    }

    fn project(exit: Exit, dest: &z80::Location) -> Option<u32> {
        use z80::{ByteRegister::*, Location::ByteRegister as Reg};
        let Exit::Z80 { hl, bc, de } = exit else {
            return None;
        };
        Some(match *dest {
            Reg(H) => u32::from(hl >> 8),
            Reg(L) => u32::from(hl & 255),
            Reg(B) => u32::from(bc >> 8),
            Reg(C) => u32::from(bc & 255),
            Reg(D) => u32::from(de? >> 8),
            Reg(E) => u32::from(de? & 255),
            _ => return None,
        })
    }
}

#[cfg(feature = "w65c816")]
mod wdc {
    use super::*;
    use crate::memory::block::W65Entry;
    use w65c816::{
        AccumulatorView::{Full, High, Low},
        AnalysisPoint, Instruction,
        Location::{self, Register},
        Mnemonic::{Mvn, Mvp},
        RegisterLocation::*,
        Width::{Eight, Sixteen},
    };

    fn block(
        op: &Instruction,
        at: &AnalysisPoint,
        read: impl Fn(&Location) -> Option<u32>,
    ) -> Result<Option<Block>, (AccessKind, Error)> {
        if !matches!(op.mnemonic, Mvn | Mvp) {
            return Ok(None);
        }
        let mode = at.mode().ok_or((Read, Error::Instruction))?;
        let value = |r| u16::try_from(read(&Register(r))?).ok();
        let c = value(Accumulator(Full)).or_else(|| {
            let low = u8::try_from(value(Accumulator(Low))?).ok()?;
            let high = u8::try_from(value(Accumulator(High))?).ok()?;
            Some(u16::from_be_bytes([high, low]))
        });
        let index = |r: fn(w65c816::Width) -> w65c816::RegisterLocation, high| {
            value(r(mode.widths().index)).or_else(|| {
                if mode.widths().index == Eight {
                    value(r(Sixteen)).map(|n| n & 255)
                } else {
                    let lo = u8::try_from(value(r(Eight))?).ok()?;
                    let hi = u8::try_from(value(high)?).ok()?;
                    Some(u16::from_be_bytes([hi, lo]))
                }
            })
        };
        let entry = W65Entry {
            mode,
            c: c.ok_or((Read, Error::Unresolved))?,
            x: index(X, XHigh).ok_or((Read, Error::Unresolved))?,
            y: index(Y, YHigh).ok_or((Write, Error::Unresolved))?,
        };
        Block::w65c816(op, entry).map(Some).map_err(|e| (Read, e))
    }

    fn project(exit: Exit, dest: &Location) -> Option<u32> {
        let Exit::W65c816 { c, x, y, dbr } = exit else {
            return None;
        };
        Some(u32::from(match *dest {
            Register(Accumulator(Full)) => c,
            Register(Accumulator(Low)) => c & 255,
            Register(Accumulator(High)) => c >> 8,
            Register(X(Eight)) => x & 255,
            Register(Y(Eight)) => y & 255,
            Register(X(Sixteen)) => x,
            Register(Y(Sixteen)) => y,
            Register(XHigh) => x >> 8,
            Register(YHigh) => y >> 8,
            Register(DataBank) => u16::from(dbr),
            _ => return None,
        }))
    }

    macro_rules! impl_wdc {
        ($($cpu:ty),+) => {$(
            impl Model for $cpu {
                fn block(ins:&Instruction,at:&AnalysisPoint,read:impl Fn(&Location)->Option<u32>+Copy)
                    ->Result<Option<Block>,(AccessKind,Error)> {
                    block(ins,at,read)
                }
                fn project(exit:Exit,dest:&Location)->Option<u32> { project(exit,dest) }
            }
        )+};
    }
    impl_wdc!(
        w65c816::W65C816M8X8,
        w65c816::W65C816M8X16,
        w65c816::W65C816M16X8,
        w65c816::W65C816M16X16
    );
}
