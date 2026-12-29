//! NEC V20/V30 User's Manual, Fig. 10-1. Compute byte i directly
//! from the effective offset in a 16-bit segment and a 20-bit bus.
//! This check conditions the offset-crossing case on admission of
//! a native word. Captured operations bound that separate predicate.
use super::*;

// Supply independent optional register reads. A malformed primary
// view is never a reason to fabricate a valid address via its alias.
#[kani::proof]
fn register_views() {
    let ax: Option<u32> = kani::any();
    let lo: Option<u32> = kani::any();
    let hi: Option<u32> = kani::any();
    let read = |l: &L| match l {
        L::Register16(r) if *r == W::AX => ax,
        L::Register8(r) if *r == B::AL => lo,
        L::Register8(r) if *r == B::AH => hi,
        _ => None,
    };
    let joined = match ax {
        Some(n) => (n < 65536).then_some(n),
        None => match (lo, hi) {
            (Some(a), Some(b)) if a < 256 && b < 256 => Some(a + 256 * b),
            _ => None,
        },
    };
    assert_eq!(word(W::AX, read).map(u32::from), joined);
    let high: bool = kani::any();
    let selected = match if high { hi } else { lo } {
        Some(n) => (n < 256).then_some(n),
        None => ax
            .filter(|n| *n < 65536)
            .map(|n| if high { n / 256 } else { n % 256 }),
    };
    assert_eq!(
        byte(if high { B::AH } else { B::AL }, read).map(u32::from),
        selected
    );
}

// No loop over the address space or access length. Select an arbitrary
// byte, then demand both its ordinal and the exact total byte count.
#[kani::proof]
fn segmented_data_bytes() {
    let seg: u16 = kani::any();
    let off: u16 = kani::any();
    let width: u8 = kani::any();
    let scalar: bool = kani::any();
    let n = u32::from(width);
    let result = parts(CodeLocation { seg, off }, width, scalar);
    let crosses = u32::from(off) + n > 65536;
    if n == 0 || (crosses && !(scalar && n == 2)) {
        assert_eq!(result, Err(Error::Unsupported));
        return;
    }
    let (a, b) = result.unwrap();
    let len = |s: ByteSpan| 1 + s.last() - s.first();
    assert!(a.last() < 1048576);
    assert!(b.is_none_or(|span| span.last() < 1048576));
    assert_eq!(len(a) + b.map_or(0, len), n);
    let i = u32::from(kani::any::<u8>());
    if i < n {
        let selected = if i < len(a) {
            a.first() + i
        } else {
            b.unwrap().first() + i - len(a)
        };
        let logical = (u32::from(off) + i) % 65536;
        let physical = (16 * u32::from(seg) + logical) % 1048576;
        assert_eq!(selected, physical);
    }
}

// A contiguous encoding keeps both the architectural IP and the
// physical bus in range. An arbitrary u32 size includes invalid inputs
// that would wrap the calculation if measured with narrow additions.
#[kani::proof]
fn segmented_code_bytes() {
    let seg: u16 = kani::any();
    let off: u16 = kani::any();
    let width: u32 = kani::any();
    let n = u64::from(width);
    let start = (16 * u64::from(seg) + u64::from(off)) % 1048576;
    let span = CodeLocation { seg, off }.instruction_bytes(width);
    let valid = n > 0 && u64::from(off) + n <= 65536 && start + n <= 1048576;
    assert_eq!(span.is_some(), valid);
    if let Some(s) = span {
        assert_eq!(u64::from(s.first()), start);
        assert_eq!(u64::from(s.last()) + 1, start + n);
    }
}

// NEC V Series U11301E Table 2-5. Exercise each displacement-bearing
// ModR/M expression, with any 16-bit displacement (including every
// sign extension of disp8). A missing register blocks only expressions
// actually using it. The absolute disp16 mode has no such expression.
#[kani::proof]
#[kani::unwind(4)]
fn modrm_offset() {
    use ::v30::{EffectiveAddressBase::*, Location::Register16};
    let rm = kani::any::<u8>() & 7;
    let disp: i16 = kani::any();
    let bx: Option<u16> = kani::any();
    let bp: Option<u16> = kani::any();
    let si: Option<u16> = kani::any();
    let di: Option<u16> = kani::any();
    let expr = match rm {
        0 => BxSi,
        1 => BxDi,
        2 => BpSi,
        3 => BpDi,
        4 => Si,
        5 => Di,
        6 => Bp,
        _ => Bx,
    };
    let actual = effective(expr, disp, |l| {
        match l {
            Register16(W::BX) => bx,
            Register16(W::BP) => bp,
            Register16(W::SI) => si,
            Register16(W::DI) => di,
            _ => None,
        }
        .map(u32::from)
    });

    let base = match rm {
        0 | 1 | 7 => bx,
        2 | 3 | 6 => bp,
        _ => Some(0),
    };
    let index = match rm {
        0 | 2 | 4 => si,
        1 | 3 | 5 => di,
        _ => Some(0),
    };
    let expected = base.zip(index).map(|(b, i)| {
        let sum = i32::from(b) + i32::from(i) + i32::from(disp);
        ((sum + 65536) % 65536) as u16
    });
    assert_eq!(actual, expected);
}
