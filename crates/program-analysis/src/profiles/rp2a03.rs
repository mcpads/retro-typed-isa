//! MOS MCS6500 Programming Manual, instruction descriptions and stack
//! operations. Track the 8-bit S register, not an absolute page-one pointer.
use crate::RegisterProfile;
use ::rp2a03::{
    AddressingMode, Instruction, Location, Mnemonic::*, Operand, RegisterLocation::*, Rp2A03,
    StatusLocation,
};

impl RegisterProfile for Rp2A03 {
    inline_encoding!();

    const RETAIN_INSTRUCTIONS: bool = true;

    fn tracks(location: &Location) -> bool {
        matches!(location, Location::Register(_) | Location::Status(_))
    }

    fn accepts_input(_: &u16, location: &Location, value: u32) -> bool {
        matches!(location, Location::Register(X | Y | StackPointer)) && u8::try_from(value).is_ok()
    }

    fn constant(
        ins: &Instruction,
        _: &u16,
        location: &Location,
        read: impl Fn(&Location) -> Option<u32>,
    ) -> Option<u32> {
        use Location::{Register, Status};
        use StatusLocation::{Carry, Decimal, InterruptDisable, Overflow};
        let byte = |reg| u8::try_from(read(&Register(reg))?).ok();
        let immediate = || match (ins.addressing_mode(), ins.operand()) {
            (AddressingMode::Immediate, Operand::Byte(n)) => Some(n),
            _ => None,
        };
        let value = match (ins.mnemonic(), *location) {
            (Lda, Register(Accumulator)) | (Ldx, Register(X)) | (Ldy, Register(Y)) => immediate()?,
            (op @ (Cmp | Cpx | Cpy), Status(flag)) => {
                let reg = match op {
                    Cmp => Accumulator,
                    Cpx => X,
                    _ => Y,
                };
                return super::compare_flags::rp_cmp(
                    flag,
                    byte(reg)?.into(),
                    immediate()?.into(),
                    0x80,
                );
            }
            (Tax, Register(X)) | (Tay, Register(Y)) => byte(Accumulator)?,
            (Txa, Register(Accumulator)) | (Txs, Register(StackPointer)) => byte(X)?,
            (Tya, Register(Accumulator)) => byte(Y)?,
            (Tsx, Register(X)) => byte(StackPointer)?,
            (Inx, Register(X)) | (Iny, Register(Y)) => {
                u8::try_from(read(location)?).ok()?.wrapping_add(1)
            }
            (Dex, Register(X)) | (Dey, Register(Y)) => {
                u8::try_from(read(location)?).ok()?.wrapping_sub(1)
            }
            (Pha | Php, Register(StackPointer)) => byte(StackPointer)?.wrapping_sub(1),
            (Pla | Plp, Register(StackPointer)) => byte(StackPointer)?.wrapping_add(1),
            (Jsr, Register(StackPointer)) => byte(StackPointer)?.wrapping_sub(2),
            (Rts, Register(StackPointer)) => byte(StackPointer)?.wrapping_add(2),
            (Brk, Register(StackPointer)) => byte(StackPointer)?.wrapping_sub(3),
            (Rti, Register(StackPointer)) => byte(StackPointer)?.wrapping_add(3),
            (Clc, Status(Carry))
            | (Cld, Status(Decimal))
            | (Cli, Status(InterruptDisable))
            | (Clv, Status(Overflow)) => 0,
            (Sec, Status(Carry))
            | (Sed, Status(Decimal))
            | (Sei | Brk, Status(InterruptDisable)) => 1,
            // Neither stack contents nor unstable unofficial results are known.
            _ => return None,
        };
        Some(u32::from(value))
    }
}
