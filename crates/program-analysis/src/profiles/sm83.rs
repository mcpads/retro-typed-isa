//! SM83 integer subset from Pan Docs and RGBDS gbz80(7). No mapper state.
use crate::{RegisterAnalysis, RegisterProfile};
use ::sm83::{
    AluOperation as Alu, ByteOperand, ByteRegister, IndirectAddress, Instruction, Location,
    Register16, Sm83,
};
use Location::{Register, StackPointer};

fn pair_value(pair: Register16, read: impl Fn(&Location) -> Option<u32>) -> Option<u16> {
    match pair.byte_registers() {
        None => u16::try_from(read(&StackPointer)?).ok(),
        Some((high, low)) => Some(u16::from_be_bytes([
            read(&Register(high))? as u8,
            read(&Register(low))? as u8,
        ])),
    }
}

impl RegisterAnalysis<Sm83> {
    /// The 16-bit value before the instruction at this graph index. Request
    /// both component registers (or SP) when building the analysis.
    pub fn pair_before(&self, index: usize, pair: Register16) -> Option<u16> {
        pair_value(pair, |l| self.before(index, l)?.constant)
    }
}

fn alu(op: Alu, left: Option<u8>, right: u8) -> Option<u8> {
    match op {
        Alu::Add => Some(left?.wrapping_add(right)),
        Alu::Sub => Some(left?.wrapping_sub(right)),
        Alu::And if right == 0 => Some(0),
        Alu::And => Some(left? & right),
        Alu::Or => Some(left? | right),
        Alu::Xor => Some(left? ^ right),
        Alu::Adc | Alu::Sbc | Alu::Cp => None,
    }
}

impl RegisterProfile for Sm83 {
    fn tracks(l: &Location) -> bool {
        matches!(l, Register(_) | StackPointer | Location::Status(_))
    }

    fn constant(
        i: &Instruction,
        _: &u16,
        dest: &Location,
        read: impl Fn(&Location) -> Option<u32>,
    ) -> Option<u32> {
        use Instruction::*;
        use Register16::{Hl, Sp};
        let pair = |r| pair_value(r, &read);
        let part = |r: Register16, n: u16| match (r.byte_registers(), *dest) {
            (None, StackPointer) => Some(u32::from(n)),
            (Some((high, _)), Register(b)) if b == high => Some(u32::from(n >> 8)),
            (Some((_, low)), Register(b)) if b == low => Some(u32::from(n & 0xff)),
            _ => None,
        };
        match *i {
            Load16Immediate(r, n) => return part(r, n),
            Increment16(r) => return part(r, pair(r)?.wrapping_add(1)),
            Decrement16(r) => return part(r, pair(r)?.wrapping_sub(1)),
            AddHl(r) => return part(Hl, pair(Hl)?.wrapping_add(pair(r)?)),
            LoadSpFromHl => return part(Sp, pair(Hl)?),
            AddSp(n) | LoadHlFromSpPlus(n) => {
                let result = if matches!(i, AddSp(_)) { Sp } else { Hl };
                return part(result, pair(Sp)?.wrapping_add_signed(i16::from(n)));
            }
            LoadIndirectFromA(a) | LoadAFromIndirect(a) => {
                let delta = match a {
                    IndirectAddress::HlIncrement => 1,
                    IndirectAddress::HlDecrement => -1,
                    _ => return None,
                };
                return part(Hl, pair(Hl)?.wrapping_add_signed(delta));
            }
            Push(_) | Restart(_) | Call(_) => return part(Sp, pair(Sp)?.wrapping_sub(2)),
            Pop(_) | Return | ReturnFromInterrupt => return part(Sp, pair(Sp)?.wrapping_add(2)),
            _ => {}
        }
        let Register(r) = *dest else { return None };
        let byte = |r| read(&Register(r)).map(|n| n as u8);
        let acc = byte(ByteRegister::A);
        Some(u32::from(match *i {
            Load8Immediate(_, value) => value,
            Load8(_, src) => byte(src.register()?)?,
            Increment8(_) => byte(r)?.wrapping_add(1),
            Decrement8(_) => byte(r)?.wrapping_sub(1),
            ComplementA => !acc?,
            Alu8(Alu::Xor | Alu::Sub, ByteOperand::A) => 0,
            Alu8(op, src) => alu(op, acc, byte(src.register()?)?)?,
            AluImmediate(op, n) => alu(op, acc, n)?,
            _ => return None,
        }))
    }
}
