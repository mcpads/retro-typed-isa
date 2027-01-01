//! Intel 80386 PRM §§2.3–2.5, 3.1 and 17. Only a complete dword view can
//! bind a GPR on entry. A subsequent partial write preserves the unaffected
//! bits of that same register. LEA forms an offset without consulting a cache.
use crate::RegisterProfile;
use ::i386::{
    Address16Base as Base, AddressSize, AnalysisPoint, BinaryOperation as Bin, EffectiveAddress,
    Flag, GeneralRegister as G, I386Code16, I386Code32, Immediate, Instruction, Location as L,
    Operand as O, Operation as Op, Register8 as B, Register16 as W, Register32 as D,
    UnaryOperation as Unary,
};
use G::{Byte, Doubleword, Word};
use L::GeneralRegister as Gpr;

type Value = Option<u32>;

pub(crate) fn view(r: G) -> (u8, u32, u32) {
    match r {
        Byte(b) => (b.index() % 4, u32::from(b.index() / 4) * 8, 0xff),
        Word(w) => (w.index(), 0, 0xffff),
        Doubleword(d) => (d.index(), 0, u32::MAX),
    }
}

/// An address operand may use only a subregister of a caller-supplied value.
pub(crate) fn register(r: G, read: impl Fn(&L) -> Value) -> Value {
    let (index, shift, mask) = view(r);
    if let Some(value) = read(&Gpr(r)) {
        return (value <= mask).then_some(value);
    }
    if let Byte(_) = r
        && let Some(n) = read(&Gpr(Word(W::from_index(index)?)))
    {
        return (n <= 0xffff).then_some((n >> shift) & mask);
    }
    if let Some(n) = read(&Gpr(Doubleword(D::from_index(index)?))) {
        return Some((n >> shift) & mask);
    }
    if matches!(r, Word(_)) && index < 4 {
        let lane = |k| u8::try_from(read(&Gpr(Byte(B::from_index(k)?)))?).ok();
        return Some(u16::from_le_bytes([lane(index)?, lane(index + 4)?]).into());
    }
    None
}

pub(crate) fn pointer(size: AddressSize, r: D) -> G {
    match size {
        AddressSize::Bits16 => Word(W::from_index(r.index()).unwrap()),
        AddressSize::Bits32 => Doubleword(r),
    }
}

pub(crate) fn truncate(size: AddressSize, value: u32) -> u32 {
    match size {
        AddressSize::Bits16 => value & 0xffff,
        AddressSize::Bits32 => value,
    }
}

pub(crate) fn effective(address: EffectiveAddress, read: impl Fn(&L) -> Value) -> Value {
    let displacement = match address {
        EffectiveAddress::Bits16 { displacement, .. }
        | EffectiveAddress::Bits32 { displacement, .. } => displacement,
    };
    let mut offset = displacement
        .absolute_value()
        .or_else(|| displacement.signed_value().map(|d| d as u32))?;
    match address {
        EffectiveAddress::Bits16 { base, .. } => {
            let registers: &[W] = match base {
                Base::BxSi => &[W::Bx, W::Si],
                Base::BxDi => &[W::Bx, W::Di],
                Base::BpSi => &[W::Bp, W::Si],
                Base::BpDi => &[W::Bp, W::Di],
                Base::Si => &[W::Si],
                Base::Di => &[W::Di],
                Base::Bp => &[W::Bp],
                Base::Bx => &[W::Bx],
                Base::Direct => &[],
            };
            for &r in registers {
                offset = offset.wrapping_add(register(Word(r), &read)?);
            }
        }
        EffectiveAddress::Bits32 { base, index, .. } => {
            if let Some(r) = base {
                offset = offset.wrapping_add(register(Doubleword(r), &read)?);
            }
            if let Some(i) = index {
                let n = register(Doubleword(i.register()), &read)?;
                offset = offset.wrapping_add(n.wrapping_mul(u32::from(i.scale().factor())));
            }
        }
    }
    Some(truncate(address.address_size(), offset))
}

pub(crate) fn source(op: &O, read: impl Fn(&L) -> Value) -> Value {
    Some(match *op {
        O::GeneralRegister(r) => register(r, read)?,
        O::Immediate(Immediate::Byte(n)) => n.into(),
        O::Immediate(Immediate::Word(n)) => n.into(),
        O::Immediate(Immediate::Doubleword(n)) => n,
        O::Immediate(Immediate::SignExtendedByte(n)) => i32::from(n) as u32,
        _ => return None,
    })
}

fn fold(i: &Instruction, at: &AnalysisPoint, r: G, read: impl Fn(&L) -> Value) -> Value {
    use O::GeneralRegister as Reg;
    let size = at.stack_address_size;
    let sp = pointer(size, D::Esp);
    let width = i
        .prefixes()
        .effective_operand_size(i.code_mode())
        .byte_len() as u32;
    let old = || register(r, &read);
    let n = match (i.operation(), i.operands()) {
        (Op::Move | Op::MoveZeroExtend, [Reg(dst), src]) if *dst == r => source(src, &read)?,
        (Op::MoveSignExtend, [Reg(dst), Reg(src)]) if *dst == r => {
            let x = register(*src, &read)?;
            match src {
                Byte(_) => i32::from(x as i8) as u32,
                Word(_) => i32::from(x as i16) as u32,
                Doubleword(_) => return None,
            }
        }
        (Op::LoadEffectiveAddress, [Reg(dst), O::Memory(m)]) if *dst == r => {
            effective(m.address(), &read)?
        }
        (Op::Exchange, [Reg(a), Reg(b)]) if *a == r || *b == r => {
            register(if *a == r { *b } else { *a }, &read)?
        }
        (Op::Binary(op), [Reg(dst), src]) if *dst == r => {
            if matches!(op, Bin::Subtract | Bin::ExclusiveOr) && *src == Reg(r) {
                return Some(0);
            }
            let x = old()?;
            let y = source(src, &read)?;
            match op {
                Bin::Add => x.wrapping_add(y),
                Bin::Subtract => x.wrapping_sub(y),
                Bin::And => x & y,
                Bin::Or => x | y,
                Bin::ExclusiveOr => x ^ y,
                _ => return None,
            }
        }
        (Op::Unary(op), [Reg(dst)]) if *dst == r => match op {
            Unary::Increment => old()?.wrapping_add(1),
            Unary::Decrement => old()?.wrapping_sub(1),
            Unary::Not => !old()?,
            Unary::Negate => old()?.wrapping_neg(),
            _ => return None,
        },
        (Op::Loop(_), _) => old()?.wrapping_sub(1),
        (Op::String { width, .. }, _)
            if matches!(r, Word(W::Si | W::Di) | Doubleword(D::Esi | D::Edi)) =>
        {
            let step = width.byte_len() as u32;
            match read(&L::Flag(Flag::Direction))? {
                0 => old()?.wrapping_add(step),
                1 => old()?.wrapping_sub(step),
                _ => return None,
            }
        }
        // SS.B selects SP or ESP independently of the transfer width.
        (Op::Push | Op::PushFlags, _) if r == sp => old()?.wrapping_sub(width),
        (Op::Pop, [Reg(Word(W::Sp) | Doubleword(D::Esp))]) => return None,
        (Op::Pop | Op::PopFlags, _) if r == sp => old()?.wrapping_add(width),
        (Op::PushAll, _) if r == sp => old()?.wrapping_sub(8 * width),
        (Op::PopAll, _) if r == sp => old()?.wrapping_add(8 * width),
        (
            Op::Enter,
            [
                O::Immediate(Immediate::Word(locals)),
                O::Immediate(Immediate::Byte(level)),
            ],
        ) => {
            let frame = register(sp, &read)?.wrapping_sub(width);
            if r == sp {
                frame
                    .wrapping_sub(width * u32::from(level & 31))
                    .wrapping_sub(u32::from(*locals))
            } else if r == pointer(size, D::Ebp) {
                // Only propagate the saved frame when its width agrees
                // with the stack pointer captured after the first push.
                frame
            } else {
                return None;
            }
        }
        (Op::Leave, _) if r == sp => register(pointer(size, D::Ebp), &read)?.wrapping_add(width),
        (Op::ReturnNear, args) if r == sp => {
            let discard = match args {
                [] => 0,
                [O::Immediate(Immediate::Word(n))] => u32::from(*n),
                _ => return None,
            };
            old()?.wrapping_add(width).wrapping_add(discard)
        }
        _ => return None,
    };
    Some(n & view(r).2)
}

pub(crate) fn replace(target: G, written: G, value: u32, read: impl Fn(&L) -> Value) -> Value {
    let (wanted, shift, mask) = view(target);
    let (changed, pos, bits) = view(written);
    if wanted != changed {
        return None;
    }
    let replacement = (value & bits) << pos;
    let keep = (mask << shift) & !(bits << pos);
    let retained = if keep == 0 {
        0
    } else {
        (register(target, &read)? << shift) & keep
    };
    Some(((replacement | retained) >> shift) & mask)
}

macro_rules! profile {
    ($cpu:ty) => {
        impl RegisterProfile for $cpu {
            inline_encoding!();

            const RETAIN_INSTRUCTIONS: bool = true;

            fn tracks(l: &L) -> bool {
                matches!(
                    l,
                    Gpr(_) | L::Flag(_) | L::IoPrivilegeLevel | L::Flags | L::SegmentRegister(_)
                )
            }

            fn entry_base(l: &L) -> bool {
                matches!(l, Gpr(Doubleword(_)))
            }

            fn accepts_input(_: &AnalysisPoint, location: &L, value: u32) -> bool {
                Self::entry_base(location)
                    || (value <= 1
                        && matches!(
                            location,
                            L::Flag(
                                Flag::Parity
                                    | Flag::Sign
                                    | Flag::Zero
                                    | Flag::Carry
                                    | Flag::Overflow
                            )
                        ))
            }

            fn constant(
                i: &Instruction,
                at: &AnalysisPoint,
                l: &L,
                read: impl Fn(&L) -> Value,
            ) -> Value {
                match *l {
                    Gpr(r) => fold(i, at, r, read),
                    L::Flag(Flag::Direction) => match i.operation() {
                        Op::ClearDirection => Some(0),
                        Op::SetDirection => Some(1),
                        _ => None,
                    },
                    _ => None,
                }
            }

            fn overlapping_constant(
                i: &Instruction,
                at: &AnalysisPoint,
                l: &L,
                written: &L,
                read: impl Fn(&L) -> Value,
            ) -> Value {
                let (Gpr(target), Gpr(changed)) = (*l, *written) else {
                    return None;
                };
                replace(target, changed, fold(i, at, changed, &read)?, read)
            }
        }
    };
}
profile!(I386Code16);
profile!(I386Code32);
