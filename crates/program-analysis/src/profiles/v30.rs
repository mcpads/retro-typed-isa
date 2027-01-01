//! NEC V Series U11301E, §1.3, Table 2-6 and Appendix A.1. The V30MZ
//! core manual §§3.4–3.5 uses the same sixteen-bit effective addresses.
use super::RegisterProfile;
use ::v30::{
    AnalysisPoint, EffectiveAddressBase, EffectiveAddressDisplacement, Instruction as I,
    Location as L,
    Location::{Register8 as Byte, Register16 as Word, SegmentRegister as Segment},
    Operand as O, Register8 as B, Register16 as W, SegmentRegister as S, V30,
};

type Value = Option<u32>;

fn project(word: u32, byte: B) -> u32 {
    (word >> if byte.is_high() { 8 } else { 0 }) & 0xff
}

// Only a missing primary view permits reconstruction. A supplied value
// wider than its architectural view cannot justify a narrower result.
pub(crate) fn byte(r: B, read: impl Fn(&L) -> Value) -> Option<u8> {
    if let Some(n) = read(&Byte(r)) {
        return u8::try_from(n).ok();
    }
    let n = u16::try_from(read(&Word(r.parent()))?).ok()?;
    Some(n.to_le_bytes()[usize::from(r.is_high())])
}

pub(crate) fn word(r: W, read: impl Fn(&L) -> Value) -> Option<u16> {
    if let Some(n) = read(&Word(r)) {
        return u16::try_from(n).ok();
    }
    let (lo, hi) = r.byte_registers()?;
    Some(u16::from_le_bytes([
        u8::try_from(read(&Byte(lo))?).ok()?,
        u8::try_from(read(&Byte(hi))?).ok()?,
    ]))
}

fn names(operand: &O, location: &L) -> bool {
    match (operand, location) {
        (O::Reg8(x), Byte(y)) => x == y,
        (O::Reg16(x), Word(y)) => x == y,
        (O::Sreg(x), Segment(y)) => x == y,
        _ => false,
    }
}

// LDEA and ModR/M data operands form the same unsigned offset. No
// segment contributes until the actual memory reference.
pub(crate) fn effective(
    base: EffectiveAddressBase,
    displacement: i16,
    read: impl Fn(&L) -> Value + Copy,
) -> Option<u16> {
    v30::base_registers(base)
        .iter()
        .try_fold(displacement as u16, |ea, &r| {
            Some(ea.wrapping_add(word(r, read)?))
        })
}

// Ignore only prefixes which leave the scalar operation intact.
pub(crate) fn bare(mut ins: &I) -> &I {
    while let I::SegmentOverride { instruction, .. } | I::BusLock(instruction) = ins {
        ins = instruction;
    }
    ins
}

pub(crate) fn replace(l: &L, written: &L, n: u32, read: impl Fn(&L) -> Value) -> Value {
    match (l, written) {
        _ if l == written => Some(n),
        (Byte(b), Word(_)) => Some(project(n, *b)),
        (Word(w), Byte(b)) => {
            let (lo, hi) = w.byte_registers()?;
            if b.is_high() {
                Some(u32::from(byte(lo, read)?) | (n << 8))
            } else {
                Some(n | (u32::from(byte(hi, read)?) << 8))
            }
        }
        _ => None,
    }
}

impl RegisterProfile for V30 {
    inline_encoding!();

    const RETAIN_INSTRUCTIONS: bool = true;

    fn tracks(l: &L) -> bool {
        matches!(
            l,
            Word(_) | Byte(_) | L::SegmentRegister(_) | L::Flags | L::Flag(_) | L::ModeWriteEnable
        )
    }

    fn accepts_input(_: &AnalysisPoint, l: &L, n: u32) -> bool {
        // Bind only the complete view so AL and AX cannot disagree.
        // CS is selected by the placement, including after a far jump.
        use v30::Flag::*;
        (matches!(l, Word(_) | Segment(S::DS | S::ES | S::SS)) && n <= 0xffff)
            || (n <= 1 && matches!(l, L::Flag(Parity | Sign | Zero | Carry | Overflow)))
    }

    fn constant(i: &I, at: &AnalysisPoint, l: &L, read: impl Fn(&L) -> Value) -> Value {
        let i = bare(i);
        let word_delta = |r, n: u16| Some(u32::from(word(r, &read)?.wrapping_add(n)));
        let source = match i {
            I::Mov { dest, src } if names(dest, l) => src,
            I::Lea { dest, src } if *l == Word(*dest) => {
                return Some(
                    match src.displacement() {
                        EffectiveAddressDisplacement::Absolute(n) => n,
                        EffectiveAddressDisplacement::Signed(d) => effective(src.base(), d, &read)?,
                    }
                    .into(),
                );
            }
            I::Push { .. } | I::Pushf if *l == Word(W::SP) => return word_delta(W::SP, 0xfffe),
            I::Pop { dest: O::Reg16(r) } if *r == W::SP => return None,
            I::Pop { .. } | I::Popf if *l == Word(W::SP) => return word_delta(W::SP, 2),
            I::Inc { dest: O::Reg16(r) } if *l == Word(*r) => return word_delta(*r, 1),
            I::Dec { dest: O::Reg16(r) } if *l == Word(*r) => return word_delta(*r, 0xffff),
            I::Add {
                dest: O::Reg16(r),
                src: O::Imm16(n),
            } if *l == Word(*r) => return word_delta(*r, *n),
            I::Sub {
                dest: O::Reg16(r),
                src: O::Imm16(n),
            } if *l == Word(*r) => return word_delta(*r, n.wrapping_neg()),
            I::Xchg { a, b } if names(a, l) => b,
            I::Xchg { a, b } if names(b, l) => a,
            I::Cbw if *l == Byte(B::AH) => {
                return Some(if byte(B::AL, read)? & 0x80 != 0 {
                    0xff
                } else {
                    0
                });
            }
            I::Cwd if *l == Word(W::DX) => {
                return Some(if word(W::AX, read)? & 0x8000 != 0 {
                    0xffff
                } else {
                    0
                });
            }
            _ => return None,
        };
        match source {
            O::Reg8(r) => byte(*r, read).map(u32::from),
            O::Reg16(r) => word(*r, read).map(u32::from),
            O::Sreg(S::CS) => Some(at.location.seg.into()),
            O::Sreg(r) => read(&Segment(*r)).filter(|n| *n <= 0xffff),
            O::Imm8(n) => Some(u32::from(*n)),
            O::Imm16(n) => Some(u32::from(*n)),
            _ => None,
        }
    }

    fn overlapping_constant(
        i: &I,
        at: &AnalysisPoint,
        l: &L,
        written: &L,
        read: impl Fn(&L) -> Value,
    ) -> Value {
        let n = Self::constant(i, at, written, &read)?;
        replace(l, written, n, read)
    }

    fn combined_constant(i: &I, _: &AnalysisPoint, l: &L, read: impl Fn(&L) -> Value) -> Value {
        let (
            I::Xchg {
                a: O::Reg8(a),
                b: O::Reg8(b),
            },
            Word(w),
        ) = (i, l)
        else {
            return None;
        };
        if a.parent() != *w || b.parent() != *w {
            return None;
        }
        let old = word(*w, read)?;
        Some(u32::from(if a == b { old } else { old.swap_bytes() }))
    }
}

// The MZ profile has already admitted the form and computed its own
// architectural writes (including its narrower ENTER level). Only the
// register expressions shared by those writes are delegated.
#[cfg(feature = "v30mz")]
impl RegisterProfile for v30mz::V30Mz {
    inline_encoding!();

    const RETAIN_INSTRUCTIONS: bool = true;

    fn tracks(l: &L) -> bool {
        V30::tracks(l)
    }

    fn accepts_input(at: &AnalysisPoint, l: &L, n: u32) -> bool {
        V30::accepts_input(at, l, n)
    }

    fn constant(
        i: &v30mz::Instruction,
        at: &AnalysisPoint,
        l: &L,
        read: impl Fn(&L) -> Value,
    ) -> Value {
        V30::constant(i.as_v_series(), at, l, read)
    }

    fn overlapping_constant(
        i: &v30mz::Instruction,
        at: &AnalysisPoint,
        l: &L,
        written: &L,
        read: impl Fn(&L) -> Value,
    ) -> Value {
        V30::overlapping_constant(i.as_v_series(), at, l, written, read)
    }

    fn combined_constant(
        i: &v30mz::Instruction,
        at: &AnalysisPoint,
        l: &L,
        read: impl Fn(&L) -> Value,
    ) -> Value {
        V30::combined_constant(i.as_v_series(), at, l, read)
    }
}
