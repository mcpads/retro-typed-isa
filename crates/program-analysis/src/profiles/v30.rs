//! NEC V Series U11301E, Table 2-6 and Appendix A.1, MOV, XCH, CVTBW and CVTWL.
use super::RegisterProfile;
use ::v30::{
    AnalysisPoint, Instruction as I, Location as L,
    Location::{Register8 as Byte, Register16 as Word},
    Operand as O, Register8 as B, Register16 as W, V30,
};

type Value = Option<u32>;

fn project(word: u32, byte: B) -> u32 {
    (word >> if byte.is_high() { 8 } else { 0 }) & 0xff
}

fn byte(r: B, read: impl Fn(&L) -> Value) -> Value {
    read(&Byte(r)).or_else(|| Some(project(read(&Word(r.parent()))?, r)))
}

fn word(r: W, read: impl Fn(&L) -> Value) -> Value {
    read(&Word(r)).or_else(|| {
        let (lo, hi) = r.byte_registers()?;
        Some(read(&Byte(lo))? | (read(&Byte(hi))? << 8))
    })
}

fn names(operand: &O, location: &L) -> bool {
    match (operand, location) {
        (O::Reg8(x), Byte(y)) => x == y,
        (O::Reg16(x), Word(y)) => x == y,
        _ => false,
    }
}

impl RegisterProfile for V30 {
    fn tracks(l: &L) -> bool {
        matches!(
            l,
            Word(_) | Byte(_) | L::SegmentRegister(_) | L::Flags | L::Flag(_)
        )
    }

    fn constant(i: &I, _: &AnalysisPoint, l: &L, read: impl Fn(&L) -> Value) -> Value {
        let source = match i {
            I::Mov { dest, src } if names(dest, l) => src,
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
            O::Reg8(r) => byte(*r, read),
            O::Reg16(r) => word(*r, read),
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
        match (l, written) {
            (Byte(b), Word(_)) => Some(project(n, *b)),
            (Word(w), Byte(b)) => {
                let (lo, hi) = w.byte_registers()?;
                if b.is_high() {
                    Some(byte(lo, read)? | (n << 8))
                } else {
                    Some(n | (byte(hi, read)? << 8))
                }
            }
            _ => None,
        }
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
        let old = word(*w, read)? as u16;
        Some(u32::from(if a == b { old } else { old.swap_bytes() }))
    }
}
