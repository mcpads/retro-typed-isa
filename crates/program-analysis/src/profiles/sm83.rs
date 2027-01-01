//! SM83 integer subset from Pan Docs and RGBDS gbz80(7). No mapper state.
use crate::{RegisterAnalysis, RegisterProfile};
use ::sm83::{
    AluOperation as Alu, ByteOperand, ByteRegister, IndirectAddress, Instruction, Location,
    MemoryAddress, Register16, RotateShiftOperation as Shift, Sm83, StatusLocation::Carry,
};
use Location::{Register, StackPointer};
use typed_isa_core::LocationAccess;

pub(crate) fn pair_value(pair: Register16, read: impl Fn(&Location) -> Option<u32>) -> Option<u16> {
    match pair.byte_registers() {
        None => u16::try_from(read(&StackPointer)?).ok(),
        Some((high, low)) => Some(u16::from_be_bytes([
            read(&Register(high))? as u8,
            read(&Register(low))? as u8,
        ])),
    }
}

pub(crate) fn address(m: MemoryAddress, read: impl Fn(&Location) -> Option<u32>) -> Option<u16> {
    match m {
        MemoryAddress::Direct(n) => Some(n),
        MemoryAddress::RegisterIndirect(pair) => pair_value(pair, read),
        MemoryAddress::HighPageC => read(&Register(ByteRegister::C)).map(|c| 0xff00 | c as u16),
        MemoryAddress::Stack | MemoryAddress::StackRelative(_) => Some(
            pair_value(Register16::Sp, read)?.wrapping_add_signed(i16::from(m.stack_offset()?)),
        ),
    }
}

impl RegisterAnalysis<Sm83> {
    /// The 16-bit value before the instruction at this graph index. Request
    /// both component registers (or SP) when building the analysis.
    pub fn pair_before(&self, index: usize, pair: Register16) -> Option<u16> {
        pair_value(pair, |l| self.before(index, l)?.constant)
    }

    /// Byte accesses at a reachable SM83 graph index. Resolve register operands
    /// from the incoming facts, before any HL update. Use the incoming SP for stack
    /// bytes. Preserve unknown operands and conditionality. This does not select a cartridge bank.
    pub fn memory_accesses(
        &self,
        index: usize,
    ) -> Option<impl Iterator<Item = LocationAccess<MemoryAddress>> + '_> {
        let facts = &self.graph().facts().instructions().get(index)?.semantics;
        Some(facts.location_accesses.iter().filter_map(move |access| {
            let Location::Memory(address) = access.location else {
                return None;
            };
            let resolved = self::address(address, |l| self.before(index, l)?.constant);
            Some(LocationAccess {
                location: resolved.map_or(address, MemoryAddress::Direct),
                kind: access.kind,
                occurrence: access.occurrence,
            })
        }))
    }
}

fn alu(
    op: Alu,
    left: Option<u8>,
    right: Option<u8>,
    carry: Option<u8>,
    dest: &Location,
) -> Option<u32> {
    let wants_carry = *dest == Location::Status(Carry);
    if !wants_carry && (op == Alu::Cp || *dest != Register(ByteRegister::A)) {
        return None;
    }
    // Keep the ninth bit of the operand plus carry. In particular,
    // $ff - ($ff + 1) borrows even though the low byte of $ff + 1 is zero.
    let wide = match op {
        Alu::Add => i16::from(left?) + i16::from(right?),
        Alu::Adc => i16::from(left?) + i16::from(right?) + i16::from(carry?),
        Alu::Sub | Alu::Cp => i16::from(left?) - i16::from(right?),
        Alu::Sbc => i16::from(left?) - i16::from(right?) - i16::from(carry?),
        Alu::And | Alu::Or | Alu::Xor if wants_carry => 0,
        Alu::And if right == Some(0) => 0,
        Alu::And => i16::from(left? & right?),
        Alu::Or if right == Some(0xff) => 0xff,
        Alu::Or => i16::from(left? | right?),
        Alu::Xor => i16::from(left? ^ right?),
    };
    if wants_carry {
        Some(u32::from(!(0..=255).contains(&wide)))
    } else {
        Some(u32::from(wide as u8))
    }
}

impl RegisterProfile for Sm83 {
    inline_encoding!();

    const RETAIN_INSTRUCTIONS: bool = true;

    fn tracks(l: &Location) -> bool {
        matches!(l, Register(_) | StackPointer | Location::Status(_))
    }

    fn accepts_input(_: &u16, l: &Location, value: u32) -> bool {
        match l {
            Register(_) => u8::try_from(value).is_ok(),
            StackPointer => u16::try_from(value).is_ok(),
            _ => false,
        }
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
            AddHl(r) => {
                let (sum, carry) = pair(Hl)?.overflowing_add(pair(r)?);
                if *dest == Location::Status(Carry) {
                    return Some(u32::from(carry));
                }
                return part(Hl, sum);
            }
            LoadSpFromHl => return part(Sp, pair(Hl)?),
            AddSp(n) | LoadHlFromSpPlus(n) => {
                // The address uses a signed displacement but CY is the
                // carry from bit 7 of the unsigned low-byte addition.
                let sp = pair(Sp)?;
                if *dest == Location::Status(Carry) {
                    return Some(u32::from((sp as u8).overflowing_add(n as u8).1));
                }
                let result = if matches!(i, AddSp(_)) { Sp } else { Hl };
                return part(result, sp.wrapping_add_signed(i16::from(n)));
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
        let byte = |r| read(&Register(r)).map(|n| n as u8);
        let acc = byte(ByteRegister::A);
        let carry = || read(&Location::Status(Carry)).map(|n| n as u8);
        match *i {
            // A-A and A^A cancel for every value of A. SBC A,A still
            // consumes CY and produces the same borrow, even if A is unknown.
            Alu8(op @ (Alu::Sub | Alu::Sbc | Alu::Cp | Alu::Xor), ByteOperand::A) => {
                return alu(op, Some(0), Some(0), carry(), dest);
            }
            Alu8(op, src) => return alu(op, acc, src.register().and_then(byte), carry(), dest),
            AluImmediate(op, n) => return alu(op, acc, Some(n), carry(), dest),
            _ => {}
        }
        if *dest == Location::Status(Carry) {
            return Some(u32::from(match *i {
                SetCarryFlag => 1,
                ComplementCarryFlag => carry()? ^ 1,
                RotateShift(Shift::Swap, _) => 0,
                RotateLeftCircularA | RotateLeftA => acc? >> 7,
                RotateRightCircularA | RotateRightA => acc? & 1,
                RotateShift(Shift::Rlc | Shift::Rl | Shift::Sla, src) => {
                    byte(src.register()?)? >> 7
                }
                RotateShift(Shift::Rrc | Shift::Rr | Shift::Sra | Shift::Srl, src) => {
                    byte(src.register()?)? & 1
                }
                _ => return None,
            }));
        }
        let Register(r) = *dest else { return None };
        Some(u32::from(match *i {
            Load8Immediate(_, value) => value,
            Load8(_, src) => byte(src.register()?)?,
            Increment8(_) => byte(r)?.wrapping_add(1),
            Decrement8(_) => byte(r)?.wrapping_sub(1),
            ComplementA => !acc?,
            SetBit(bit, _) => byte(r)? | (1 << bit.value()),
            ResetBit(bit, _) => byte(r)? & !(1 << bit.value()),
            RotateLeftCircularA | RotateShift(Shift::Rlc, _) => byte(r)?.rotate_left(1),
            RotateRightCircularA | RotateShift(Shift::Rrc, _) => byte(r)?.rotate_right(1),
            RotateLeftA | RotateShift(Shift::Rl, _) => (byte(r)? << 1) | carry()?,
            RotateRightA | RotateShift(Shift::Rr, _) => (byte(r)? >> 1) | (carry()? << 7),
            RotateShift(Shift::Sla, _) => byte(r)? << 1,
            RotateShift(Shift::Sra, _) => ((byte(r)? as i8) >> 1) as u8,
            RotateShift(Shift::Srl, _) => byte(r)? >> 1,
            RotateShift(Shift::Swap, _) => byte(r)?.rotate_left(4),
            _ => return None,
        }))
    }
}
