//! Intel PRM Appendices C and D. Use widened mathematical sums and
//! differences. Count set bits by explicit positions in the low byte.
use super::{Condition, G, L, Register8, Register32, arithmetic, replace, selected};

#[kani::proof]
#[kani::unwind(10)]
fn arithmetic_and_parity() {
    let (a, b, borrow, subtract): (u32, u32, bool, bool) = kani::any();
    let modulus: i64 = match kani::any::<u8>() % 3 {
        0 => 256,
        1 => 65536,
        _ => 4294967296,
    };
    let mask = (modulus - 1) as u32;
    let actual = arithmetic(mask, a, b, subtract, borrow);
    let (x, y) = (i64::from(a) % modulus, i64::from(b) % modulus);
    let signed = |n| if n >= modulus / 2 { n - modulus } else { n };
    let apply = |x: i64, y: i64| {
        if subtract {
            x - y - i64::from(borrow)
        } else {
            x + y + i64::from(borrow)
        }
    };
    let full = apply(x, y);
    let mathematical = apply(signed(x), signed(y));
    let bits = full.rem_euclid(modulus);
    let mut parity = true;
    for i in 0..8 {
        if bits & (1 << i) != 0 {
            parity = !parity;
        }
    }
    assert_eq!(i64::from(actual.value), bits);
    assert_eq!(actual.flags & 16 != 0, parity);
    assert_eq!(actual.flags & 8 != 0, signed(bits) < 0);
    assert_eq!(actual.flags & 4 != 0, bits == 0);
    assert_eq!(actual.flags & 2 != 0, !(0..modulus).contains(&full));
    assert_eq!(actual.flags & 1 != 0, signed(bits) != mathematical);
}

#[kani::proof]
fn condition_field_and_high_byte() {
    let (p, s, z, c, o): (bool, bool, bool, bool, bool) = kani::any();
    let code = kani::any::<u8>() & 15;
    let flags =
        u8::from(p) * 16 + u8::from(s) * 8 + u8::from(z) * 4 + u8::from(c) * 2 + u8::from(o);
    // Even fields specify positive tests. The low field bit inverts.
    let expected =
        [o, c, z, c || z, s, p, s ^ o, (s ^ o) || z][usize::from(code / 2)] ^ (code % 2 == 1);
    let value = selected(Condition::from_field(code).unwrap(), flags);
    assert_eq!(value, expected);
    let initial: u32 = kani::any();
    let dest = G::Doubleword(Register32::Ebx);
    let result = replace(dest, G::Byte(Register8::Bh), u32::from(value), |l| {
        (*l == L::GeneralRegister(dest)).then_some(initial)
    });
    let mut bytes = initial.to_le_bytes();
    bytes[1] = u8::from(expected);
    assert_eq!(result, Some(u32::from_le_bytes(bytes)));
}
