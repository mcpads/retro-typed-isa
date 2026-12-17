//! Zilog Z80 CPU User Manual UM008011-0816, flag register and 8-bit
//! arithmetic and logical groups. Only the six documented flags are folded.
//! <https://www.zilog.com/docs/z80/um0080.pdf>
use crate::{RegisterAnalysis, RegisterProfile};
use ::z80::{
    AluOperation as Alu, ByteOperand as Op, ByteRegister as R, Condition, Flag as F,
    Instruction as I, Location as L, Register16, RotateShiftOperation as Shift, Z80,
};
use L::{ByteRegister as Reg, Flag, StackPointer};

pub(crate) fn pair(pair: Register16, read: impl Fn(&L) -> Option<u32>) -> Option<u16> {
    match pair.byte_registers() {
        Some((hi, lo)) => Some(u16::from_be_bytes([
            read(&Reg(hi))? as u8,
            read(&Reg(lo))? as u8,
        ])),
        None => u16::try_from(read(&StackPointer)?).ok(),
    }
}

fn part(pair: Register16, n: u16, l: &L) -> Option<u32> {
    match (pair.byte_registers(), *l) {
        (Some((hi, _)), Reg(r)) if r == hi => Some(u32::from(n >> 8)),
        (Some((_, lo)), Reg(r)) if r == lo => Some(u32::from(n & 255)),
        (None, StackPointer) => Some(n.into()),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct ResultBits {
    value: u8,
    half: bool,
    pv: bool,
    subtract: bool,
    carry: bool,
}

impl ResultBits {
    fn shift(op: Shift, x: u8, carry: Option<u32>) -> Option<Self> {
        use Shift::*;
        let value = match op {
            Rlc => x.rotate_left(1),
            Rrc => x.rotate_right(1),
            Rl => (x << 1) | u8::from(carry? != 0),
            Rr => (x >> 1) | (u8::from(carry? != 0) << 7),
            Sla => x << 1,
            Srl => x >> 1,
            Sra => ((x as i8) >> 1) as u8,
        };
        let outgoing = if matches!(op, Rlc | Rl | Sla) {
            x & 0x80 != 0
        } else {
            x & 1 != 0
        };
        Some(Self {
            value,
            half: false,
            pv: value.count_ones().is_multiple_of(2),
            subtract: false,
            carry: outgoing,
        })
    }

    fn alu(op: Alu, left: u8, right: u8, carry: bool) -> Self {
        use Alu::*;
        if matches!(op, And | Or | Xor) {
            let value = match op {
                And => left & right,
                Or => left | right,
                _ => left ^ right,
            };
            return Self {
                value,
                half: op == And,
                pv: value.count_ones().is_multiple_of(2),
                subtract: false,
                carry: false,
            };
        }
        let extra = u16::from(matches!(op, Adc | Sbc) && carry);
        let subtract = matches!(op, Sub | Sbc | Cp);
        let x = u16::from(left);
        let y = u16::from(right) + extra;
        let value = if subtract { x.wrapping_sub(y) } else { x + y } as u8;
        let same_sign = (left ^ right) & 0x80 == 0;
        Self {
            value,
            half: (value ^ left ^ right) & 0x10 != 0,
            pv: (same_sign != subtract) && (left ^ value) & 0x80 != 0,
            subtract,
            carry: if subtract { x < y } else { x + y > 255 },
        }
    }

    fn get(self, l: L) -> Option<u32> {
        Some(u32::from(match l {
            Reg(_) => return Some(self.value.into()),
            Flag(F::Sign) => self.value & 0x80 != 0,
            Flag(F::Zero) => self.value == 0,
            Flag(F::HalfCarry) => self.half,
            Flag(F::ParityOverflow) => self.pv,
            Flag(F::Subtract) => self.subtract,
            Flag(F::Carry) => self.carry,
            _ => return None,
        }))
    }
}

impl RegisterAnalysis<Z80> {
    /// Exact pair on entry to this graph node. Track both physical bytes or SP.
    pub fn pair_before(&self, index: usize, r: Register16) -> Option<u16> {
        pair(r, |l| self.before(index, l)?.constant)
    }
    /// Taken sense of a documented condition, if its input flag is known.
    pub fn condition_before(&self, index: usize, c: Condition) -> Option<bool> {
        let (flag, want) = c.flag_test();
        Some(self.before(index, &Flag(flag))?.constant? == u32::from(want))
    }
}

impl RegisterProfile for Z80 {
    fn tracks(l: &L) -> bool {
        match l {
            Reg(R::F | R::AlternateF) => false,
            Reg(_) | Flag(_) | StackPointer => true,
            _ => false,
        }
    }
    fn constant(i: &I, _: &u16, dest: &L, read: impl Fn(&L) -> Option<u32>) -> Option<u32> {
        use I::*;
        use Register16::{Hl, Sp};
        let byte = |op: Op| read(&Reg(op.register()?)).map(|v| v as u8);
        let word = |p| pair(p, &read);
        let result = |op, left, right| {
            let carry = matches!(op, Alu::Adc | Alu::Sbc) && read(&Flag(F::Carry))? != 0;
            ResultBits::alu(op, left, right, carry).get(*dest)
        };
        match *i {
            LdRR(_, src) => Some(byte(src)?.into()),
            LdRImm(_, n) => Some(n.into()),
            LdRRImm(p, n) => part(p, n, dest),
            IncRR(p) => part(p, word(p)?.wrapping_add(1), dest),
            DecRR(p) => part(p, word(p)?.wrapping_sub(1), dest),
            LdSPHL => part(Sp, word(Hl)?, dest),
            AddHLRR(p) => {
                let x = word(Hl)?;
                let y = word(p)?;
                match *dest {
                    Flag(F::HalfCarry) => Some(u32::from((x & 0xfff) + (y & 0xfff) > 0xfff)),
                    Flag(F::Carry) => Some(u32::from(x.overflowing_add(y).1)),
                    Flag(F::Subtract) => Some(0),
                    _ => part(Hl, x.wrapping_add(y), dest),
                }
            }
            Push(_) | PushIx(_) | Call(_) | Rst(_) => part(Sp, word(Sp)?.wrapping_sub(2), dest),
            Pop(_) | PopIx(_) | Ret | Retn | Reti => part(Sp, word(Sp)?.wrapping_add(2), dest),
            ExDEHL => {
                let Reg(r) = *dest else { return None };
                read(&Reg(match r {
                    R::D => R::H,
                    R::E => R::L,
                    R::H => R::D,
                    R::L => R::E,
                    _ => return None,
                }))
            }
            AluR(op @ (Alu::Xor | Alu::Sub | Alu::Cp), Op::A) => result(op, 0, 0),
            AluImm(Alu::And, 0) => result(Alu::And, 0, 0),
            AluImm(op, n) => result(op, byte(Op::A)?, n),
            AluR(op, r) => result(op, byte(Op::A)?, byte(r)?),
            Rot(op, r) => ResultBits::shift(op, byte(r)?, read(&Flag(F::Carry)))?.get(*dest),
            IncR(r) => result(Alu::Add, byte(r)?, 1),
            DecR(r) => result(Alu::Sub, byte(r)?, 1),
            Djnz(_) => Some(byte(Op::B)?.wrapping_sub(1).into()),
            Scf => Some(u32::from(*dest == Flag(F::Carry))),
            _ => None,
        }
    }
}
