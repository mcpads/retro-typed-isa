//! NEC U10082E Tables 5-9 and 5-10. Keep the PSW positions,
//! signed order and shifted-out bit independent of flag production.
use super::{Condition::*, I, Op, R, Shift, produced, psw, shift_flags, test};

#[kani::proof]
fn psw_conditions() {
    let raw: u32 = kani::any();
    let z = raw & 1 != 0;
    let s = raw & 2 != 0;
    let ov = raw & 4 != 0;
    let cy = raw & 8 != 0;
    let direct = [ov, cy, z, cy || z, s, true, s ^ ov, (s ^ ov) || z];
    let cc = kani::any::<u8>() & 15;
    let table = [
        Overflow,
        CarryOrLower,
        ZeroOrEqual,
        NotHigher,
        Negative,
        Always,
        LessThan,
        LessOrEqual,
        NoOverflow,
        NoCarryOrNotLower,
        NotZeroOrNotEqual,
        Higher,
        Positive,
        Never,
        GreaterOrEqual,
        GreaterThan,
    ];
    assert_eq!(
        test(table[usize::from(cc)], psw(raw)),
        direct[usize::from(cc % 8)] ^ (cc >= 8)
    );
}

#[kani::proof]
fn cmp_orders() {
    let (a, b): (u32, u32) = kani::any();
    let (lhs, rhs) = (R::new(1).unwrap(), R::new(2).unwrap());
    let ins = I::Register {
        operation: Op::Compare,
        source: rhs,
        destination: lhs,
    };
    let status = produced(&ins, 0, |l| match l {
        super::L::Register(r) if *r == lhs => Some(a),
        super::L::Register(r) if *r == rhs => Some(b),
        _ => None,
    })
    .unwrap();
    let signed = i64::from(a as i32) - i64::from(b as i32);
    assert_eq!(test(ZeroOrEqual, status), a == b);
    assert_eq!(test(CarryOrLower, status), a < b);
    assert_eq!(test(NotHigher, status), a <= b);
    assert_eq!(test(LessThan, status), signed < 0);
    assert_eq!(test(LessOrEqual, status), signed <= 0);
    assert_eq!(test(Overflow, status), i32::try_from(signed).is_err());
}

#[kani::proof]
fn shifted_out() {
    let (x, count, left, sign): (u32, u32, bool, bool) = kani::any();
    let n = count % 32;
    // Extra zero beyond the end makes CY=0 when n=0.
    let (op, y, carry) = if left {
        let w = u64::from(x) << n;
        (Shift::Left, w as u32, w & (1 << 32) != 0)
    } else {
        let extended = if sign {
            i64::from(x as i32)
        } else {
            i64::from(x)
        };
        let w = (extended * 2) >> n;
        (
            if sign {
                Shift::RightArithmetic
            } else {
                Shift::Right
            },
            (w >> 1) as u32,
            w & 1 != 0,
        )
    };
    let state = shift_flags(op, x, count);
    assert_eq!(test(CarryOrLower, state), carry);
    assert_eq!(test(Negative, state), (y as i32) < 0);
    assert_eq!(test(ZeroOrEqual, state), y == 0);
    assert!(!test(Overflow, state));
}
