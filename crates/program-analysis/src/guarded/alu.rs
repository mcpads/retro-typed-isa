//! Reduced integer results. Carry on subtraction denotes a borrow.
//! Masks are the low 8, 16 or 32 bits. Parity observes only the low byte.

pub(super) const P: u8 = 16;
pub(super) const S: u8 = 8;
pub(super) const Z: u8 = 4;
pub(super) const C: u8 = 2;
pub(super) const V: u8 = 1;

#[derive(Clone, Copy, Debug)]
pub(super) struct ResultBits {
    pub value: u32,
    pub flags: u8,
}

pub(super) fn logical(mask: u32, value: u32) -> ResultBits {
    let value = value & mask;
    let flags = if (value as u8).count_ones() % 2 == 0 {
        P
    } else {
        0
    } | if value > mask / 2 { S } else { 0 }
        | if value == 0 { Z } else { 0 };
    ResultBits { value, flags }
}

// SAHF on 80386 and MOV FLAGS,AH on the NEC V series update
// four tracked bits. The overflow bit survives.
#[cfg(any(feature = "i386", feature = "v30"))]
pub(super) fn from_ah(flags: u8, ah: u8) -> u8 {
    let mut state = flags & V;
    for (mask, bit) in [(0x80, S), (0x40, Z), (4, P), (1, C)] {
        if ah & mask != 0 {
            state |= bit;
        }
    }
    state
}

pub(super) fn arithmetic(mask: u32, a: u32, b: u32, subtract: bool, carry: bool) -> ResultBits {
    let (x, y) = (a & mask, b & mask);
    let k = u32::from(carry);
    let (value, out) = if subtract {
        (
            x.wrapping_sub(y).wrapping_sub(k),
            x < y || (carry && x == y),
        )
    } else {
        (
            x.wrapping_add(y).wrapping_add(k),
            x > mask - y || (carry && x == mask - y),
        )
    };
    let mut result = logical(mask, value);
    if out {
        result.flags |= C;
    }
    // Overflow is a sign change relative to x when the two operands
    // have opposite signs on subtraction or like signs on addition.
    let sign = mask ^ (mask >> 1);
    if ((x ^ y) & sign != 0) == subtract && (result.value ^ x) & sign != 0 {
        result.flags |= V;
    }
    result
}
