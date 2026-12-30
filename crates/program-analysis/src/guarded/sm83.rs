//! RGBDS gbz80(7), flags for CP, byte operations, jumps, calls and returns.
use super::{Guard, status::status};
use crate::RegisterProfile;
use ::sm83::{
    AluOperation::Cp,
    ByteOperand, ByteRegister, Condition, Instruction as I, Location as L, Sm83,
    StatusLocation::{Carry, Zero},
};
use typed_isa_core::ProfileSemantics;

const BITS: [(L, u8); 2] = [(L::Status(Zero), 4), (L::Status(Carry), 2)];

fn passes(cc: Condition, flags: u8) -> bool {
    match cc {
        Condition::Z => flags & 4 != 0,
        Condition::Nz => flags & 4 == 0,
        Condition::C => flags & 2 != 0,
        Condition::Nc => flags & 2 == 0,
    }
}

fn zero(ins: &I, point: &u16, read: impl Fn(&L) -> Option<u32> + Copy) -> Option<bool> {
    let a = L::Register(ByteRegister::A);
    Some(match *ins {
        I::Alu8(Cp, ByteOperand::A) => true,
        I::Alu8(Cp, src) => read(&a)? == read(&L::Register(src.register()?))?,
        I::AluImmediate(Cp, n) => read(&a)? == u32::from(n),
        I::Alu8(..) | I::AluImmediate(..) => Sm83::constant(ins, point, &a, read)? == 0,
        I::Increment8(src) | I::Decrement8(src) | I::RotateShift(_, src) => {
            Sm83::constant(ins, point, &L::Register(src.register()?), read)? == 0
        }
        I::Bit(bit, src) => read(&L::Register(src.register()?))? & (1 << bit.value()) == 0,
        I::RotateLeftCircularA
        | I::RotateRightCircularA
        | I::RotateLeftA
        | I::RotateRightA
        | I::AddSp(_)
        | I::LoadHlFromSpPlus(_) => false,
        _ => return None,
    })
}

impl Guard for Sm83 {
    fn fits_value(l: &L, n: u32) -> bool {
        match l {
            L::Register(_) => n <= 0xff,
            L::StackPointer => n <= 0xffff,
            L::Status(_) => n <= 1,
            _ => false,
        }
    }

    // Only Z and C participate. Bit numbers are 0, 2, 4 and 6.
    const ENTRY: u32 = 0x55;

    fn flag_value(flags: u8, l: &L) -> Option<u32> {
        super::status::bit(&BITS, flags, l)
    }

    fn executes(ins: &I, flags: u8) -> bool {
        match *ins {
            I::CallIf(cc, _) | I::ReturnIf(cc) => passes(cc, flags),
            _ => true,
        }
    }

    fn taken(ins: &I, flags: u8) -> Option<bool> {
        match *ins {
            I::JumpIf(cc, _) | I::JumpRelativeIf(cc, _) => Some(passes(cc, flags)),
            _ => None,
        }
    }

    fn next_flags(
        ins: &I,
        point: &u16,
        facts: &ProfileSemantics<Self>,
        flags: u8,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> u32 {
        status::<Self>(ins, point, facts, flags, read, &BITS)
    }

    fn written(
        ins: &I,
        point: &u16,
        facts: &ProfileSemantics<Self>,
        _: u8,
        l: &L,
        read: impl Fn(&L) -> Option<u32> + Copy,
    ) -> Option<u32> {
        match (ins, l) {
            (_, L::Status(Zero)) => Some(u32::from(zero(ins, point, read)?)),
            (I::CallIf(..), L::StackPointer) => Some((read(l)? as u16).wrapping_sub(2).into()),
            (I::ReturnIf(_), L::StackPointer) => Some((read(l)? as u16).wrapping_add(2).into()),
            _ => crate::written_constant::<Self>(ins, point, facts, l, read),
        }
    }
}

#[cfg(kani)]
#[kani::proof]
fn sm83_compare() {
    let left: u8 = kani::any();
    let right: u8 = kani::any();
    let read = |l: &L| (*l == L::Register(ByteRegister::A)).then_some(u32::from(left));
    let ins = I::AluImmediate(Cp, right);
    let z = zero(&ins, &0, read).unwrap();
    let c = Sm83::constant(&ins, &0, &L::Status(Carry), read).unwrap();
    let flags = u8::from(z) * 4 + (c as u8) * 2;
    let compare = |cc| Sm83::taken(&I::JumpIf(cc, 0), flags);
    assert_eq!(compare(Condition::Z), Some(left == right));
    assert_eq!(compare(Condition::Nz), Some(left != right));
    assert_eq!(compare(Condition::C), Some(left < right));
    assert_eq!(compare(Condition::Nc), Some(left >= right));
}
