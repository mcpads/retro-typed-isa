//! Byte transfers from Hudson's HuC6280 software manual, §§2.3, 3.1 and 4.
//! MPRs hold bank numbers. No physical memory contents are assumed.
use crate::RegisterProfile;
use ::huc6280::{
    AddressingMode, AnalysisPoint, HuC6280, Instruction,
    Location::{self, MemoryPageRegister as Mpr, Register as Reg, Status},
    Mnemonic::*,
    Operand,
    RegisterLocation::{Accumulator as A, StackPointer as S, X, Y},
    StatusLocation::{Carry, Negative, Overflow, Zero},
    TState,
};

impl RegisterProfile for HuC6280 {
    inline_encoding!();

    const RETAIN_INSTRUCTIONS: bool = true;

    fn tracks(l: &Location) -> bool {
        matches!(
            l,
            Reg(_) | Mpr(0..=7) | Status(Negative | Zero | Carry | Overflow)
        )
    }

    fn accepts_input(_: &AnalysisPoint, l: &Location, value: u32) -> bool {
        matches!(l, Reg(_) | Mpr(0..=7)) && u8::try_from(value).is_ok()
    }

    fn constant(
        i: &Instruction,
        at: &AnalysisPoint,
        l: &Location,
        read: impl Fn(&Location) -> Option<u32>,
    ) -> Option<u32> {
        let byte = |l| u8::try_from(read(&l)?).ok();
        let reg = |r| byte(Reg(r));
        let immediate = || match (i.addressing_mode(), i.operand()) {
            (AddressingMode::Immediate, Operand::Byte(n)) => Some(n),
            _ => None,
        };
        let accumulator = i.addressing_mode() == AddressingMode::Accumulator;
        // Table 2-3-2. Resolve N and Z from the same byte as the
        // register result. CLA, CLX, CLY, TMA and swaps leave both alone.
        let dest = match (i.mnemonic(), *l) {
            (op @ (Cmp | Cpx | Cpy), Status(flag)) => {
                let source = match op {
                    Cmp => A,
                    Cpx => X,
                    _ => Y,
                };
                return super::compare_flags::hu_cmp(
                    flag,
                    reg(source)?.into(),
                    immediate()?.into(),
                    0x80,
                );
            }
            (Clc, Status(Carry)) | (Clv, Status(Overflow)) => return Some(0),
            (Sec, Status(Carry)) => return Some(1),
            (op, Status(Negative | Zero)) => Reg(match op {
                Lda | Txa | Tya => A,
                Ldx | Tax | Tsx | Inx | Dex => X,
                Ldy | Tay | Iny | Dey => Y,
                Inc | Dec | Asl | Lsr if accumulator => A,
                And | Eor | Ora if at.t_state == TState::Clear => A,
                _ => return None,
            }),
            _ => *l,
        };
        let value = match (i.mnemonic(), dest) {
            (Lda, Reg(A)) | (Ldx, Reg(X)) | (Ldy, Reg(Y)) => immediate()?,
            (Cla, Reg(A)) | (Clx, Reg(X)) | (Cly, Reg(Y)) => 0,
            (Tax | Sax, Reg(X)) | (Tay | Say, Reg(Y)) => reg(A)?,
            (Txa | Sax, Reg(A)) | (Txs, Reg(S)) | (Sxy, Reg(Y)) => reg(X)?,
            (Tya | Say, Reg(A)) | (Sxy, Reg(X)) => reg(Y)?,
            (Tsx, Reg(X)) => reg(S)?,
            (Inx, Reg(X)) | (Iny, Reg(Y)) => byte(dest)?.wrapping_add(1),
            (Dex, Reg(X)) | (Dey, Reg(Y)) => byte(dest)?.wrapping_sub(1),
            (Inc, Reg(A)) if accumulator => reg(A)?.wrapping_add(1),
            (Dec, Reg(A)) if accumulator => reg(A)?.wrapping_sub(1),
            (Asl, Reg(A)) if accumulator => reg(A)? << 1,
            (Lsr, Reg(A)) if accumulator => reg(A)? >> 1,
            (And, Reg(A)) if at.t_state == TState::Clear => reg(A)? & immediate()?,
            (Eor, Reg(A)) if at.t_state == TState::Clear => reg(A)? ^ immediate()?,
            (Ora, Reg(A)) if at.t_state == TState::Clear => reg(A)? | immediate()?,
            (Tam, Mpr(k @ 0..=7)) => {
                let Operand::Byte(mask) = i.operand() else {
                    return None;
                };
                if mask & (1 << k) == 0 {
                    return None;
                }
                reg(A)?
            }
            (Tma, Reg(A)) => {
                let Operand::Byte(mask) = i.operand() else {
                    return None;
                };
                if !mask.is_power_of_two() {
                    return None;
                }
                byte(Mpr(mask.trailing_zeros() as u8))?
            }
            (Pha | Php | Phx | Phy, Reg(S)) => reg(S)?.wrapping_sub(1),
            (Pla | Plp | Plx | Ply, Reg(S)) => reg(S)?.wrapping_add(1),
            (Bsr | Jsr, Reg(S)) => reg(S)?.wrapping_sub(2),
            (Rts, Reg(S)) => reg(S)?.wrapping_add(2),
            (Brk, Reg(S)) => reg(S)?.wrapping_sub(3),
            (Rti, Reg(S)) => reg(S)?.wrapping_add(3),
            // The transfer balances S. The payload can overlap the
            // temporary saves, so A, X and Y cannot retain constants.
            (Tai | Tdd | Tia | Tii | Tin, Reg(S)) => reg(S)?,
            _ => return None,
        };
        Some(match l {
            Status(Negative) => u32::from(value >= 0x80),
            Status(Zero) => u32::from(value == 0),
            _ => value.into(),
        })
    }
}
