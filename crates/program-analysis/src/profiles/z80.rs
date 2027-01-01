//! Zilog Z80 CPU User Manual UM008011-0816, flag register and 8-bit
//! arithmetic and logical groups. Only the six documented flags are folded.
//! <https://www.zilog.com/docs/z80/um0080.pdf>
use crate::{RegisterAnalysis, RegisterProfile};
use ::z80::{
    AluOperation as Alu, ByteOperand as Op, ByteRegister as R, Condition, Flag as F, IndexRegister,
    Instruction as I, Location as L, Register16, RotateShiftOperation as Shift, Z80,
};
use L::{ByteRegister as Reg, Flag, StackPointer};

pub(crate) fn index_bytes(index: IndexRegister) -> (R, R) {
    match index {
        IndexRegister::Ix => (R::IxHigh, R::IxLow),
        IndexRegister::Iy => (R::IyHigh, R::IyLow),
    }
}

fn read_word(bytes: Option<(R, R)>, read: impl Fn(&L) -> Option<u32>) -> Option<u16> {
    match bytes {
        Some((hi, lo)) => Some(u16::from_be_bytes([
            read(&Reg(hi))? as u8,
            read(&Reg(lo))? as u8,
        ])),
        None => u16::try_from(read(&StackPointer)?).ok(),
    }
}

pub(crate) fn pair(pair: Register16, read: impl Fn(&L) -> Option<u32>) -> Option<u16> {
    read_word(pair.byte_registers(), read)
}

pub(crate) fn index_value(r: IndexRegister, read: impl Fn(&L) -> Option<u32>) -> Option<u16> {
    read_word(Some(index_bytes(r)), read)
}

fn part(pair: Register16, n: u16, l: &L) -> Option<u32> {
    word_part(pair.byte_registers(), n, l)
}

fn word_part(bytes: Option<(R, R)>, n: u16, l: &L) -> Option<u32> {
    match (bytes, *l) {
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
    /// Exact IX or IY on entry when both physical bytes are known.
    pub fn index_before(&self, index: usize, r: IndexRegister) -> Option<u16> {
        index_value(r, |l| self.before(index, l)?.constant)
    }
    /// Taken sense of a documented condition, if its input flag is known.
    pub fn condition_before(&self, index: usize, c: Condition) -> Option<bool> {
        evaluate(c, |f| self.before(index, &Flag(f))?.constant)
    }
}

pub(crate) fn evaluate(c: Condition, read: impl Fn(F) -> Option<u32>) -> Option<bool> {
    let (flag, want) = c.flag_test();
    Some(read(flag)? == u32::from(want))
}

impl RegisterProfile for Z80 {
    inline_encoding!();

    const RETAIN_INSTRUCTIONS: bool = true;

    fn tracks(l: &L) -> bool {
        match l {
            Reg(R::F | R::AlternateF) => false,
            Reg(_) | Flag(_) | StackPointer => true,
            _ => false,
        }
    }
    fn accepts_input(_: &u16, l: &L, value: u32) -> bool {
        match l {
            Reg(_) => u8::try_from(value).is_ok(),
            StackPointer => u16::try_from(value).is_ok(),
            _ => false,
        }
    }

    fn constant(i: &I, _: &u16, dest: &L, read: impl Fn(&L) -> Option<u32>) -> Option<u32> {
        use I::*;
        use Register16::{Hl, Sp};
        let byte = |op: Op| read(&Reg(op.register()?)).map(|v| v as u8);
        let word = |p| pair(p, &read);
        let index = |r| read_word(Some(index_bytes(r)), &read);
        let index_part = |r, n| word_part(Some(index_bytes(r)), n, dest);
        let add = |x: u16, y: u16, bytes| match *dest {
            Flag(F::HalfCarry) => Some(u32::from((x & 0xfff) + (y & 0xfff) > 0xfff)),
            Flag(F::Carry) => Some(u32::from(x.overflowing_add(y).1)),
            Flag(F::Subtract) => Some(0),
            _ => word_part(bytes, x.wrapping_add(y), dest),
        };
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
            LdIxImm(r, n) => index_part(r, n),
            IncIx(r) => index_part(r, index(r)?.wrapping_add(1)),
            DecIx(r) => index_part(r, index(r)?.wrapping_sub(1)),
            LdSpIx(r) => part(Sp, index(r)?, dest),
            AddHLRR(p) => add(word(Hl)?, word(p)?, Hl.byte_registers()),
            AddIxRR(r, p) => {
                let x = index(r)?;
                // The HL selector denotes the prefixed index itself.
                let y = if p == Hl { x } else { word(p)? };
                add(x, y, Some(index_bytes(r)))
            }
            Ldi | Ldd | Cpi | Cpd | Ini | Ind | Outi | Outd => {
                let step = if matches!(i, Ldi | Cpi | Ini | Outi) {
                    1
                } else {
                    -1
                };
                match *dest {
                    Reg(R::H | R::L) => part(Hl, word(Hl)?.wrapping_add_signed(step), dest),
                    Reg(R::D | R::E) => part(
                        Register16::De,
                        word(Register16::De)?.wrapping_add_signed(step),
                        dest,
                    ),
                    Reg(R::B) if matches!(i, Ini | Ind | Outi | Outd) => {
                        Some(byte(Op::B)?.wrapping_sub(1).into())
                    }
                    Reg(R::B | R::C) => {
                        part(Register16::Bc, word(Register16::Bc)?.wrapping_sub(1), dest)
                    }
                    _ => None,
                }
            }
            Push(_) | PushIx(_) | Call(_) | Rst(_) => part(Sp, word(Sp)?.wrapping_sub(2), dest),
            Pop(_) | PopIx(_) | Ret | Retn | Reti => part(Sp, word(Sp)?.wrapping_add(2), dest),
            ExDEHL | ExAFAF | Exx => {
                // UM008011 pp. 124–126. F and F' are outside the byte
                // domain. Writing F invalidates the individual flags.
                let Reg(r) = *dest else { return None };
                let pairs: &[_] = match i {
                    ExDEHL => &[(R::D, R::H), (R::E, R::L)],
                    ExAFAF => &[(R::A, R::AlternateA)],
                    _ => &[
                        (R::B, R::AlternateB),
                        (R::C, R::AlternateC),
                        (R::D, R::AlternateD),
                        (R::E, R::AlternateE),
                        (R::H, R::AlternateH),
                        (R::L, R::AlternateL),
                    ],
                };
                let &(a, b) = pairs.iter().find(|&&(a, b)| r == a || r == b)?;
                read(&Reg(if r == a { b } else { a }))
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
