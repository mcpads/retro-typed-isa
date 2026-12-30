//! NEC U11301E, Jcc encoding fields and DBNZ family. Check the
//! instruction predicates independently of the encoded operands.
use super::{B, Cond, I, L, Loop, O, W, decision, evaluate, replace};

// These forms own no allocation. Keep recursive prefix destruction out
// of the arithmetic and branch properties.
use core::mem::ManuallyDrop;

#[kani::proof]
fn branches_by_field() {
    let (p, s, z, c, v): (bool, bool, bool, bool, bool) = kani::any();
    let flags =
        u8::from(p) * 16 + u8::from(s) * 8 + u8::from(z) * 4 + u8::from(c) * 2 + u8::from(v);
    let field = kani::any::<u8>() & 15;
    let direct = [v, c, z, c || z, s, p, s ^ v, z || (s ^ v)];
    let test = ManuallyDrop::new(I::Jcc {
        cond: Cond::from_jcc_index(field).unwrap(),
        target: 2,
    });
    assert_eq!(
        decision(&test, flags, |_| None),
        Some(direct[usize::from(field / 2)] ^ (field % 2 == 1))
    );
}

#[kani::proof]
fn counter_gate() {
    let count: u16 = kani::any();
    let zero: bool = kani::any();
    let flags = if zero { 4 } else { 0 };
    let read = |l: &L| (*l == L::Register16(W::CX)).then_some(u32::from(count));
    let gate = |condition| {
        decision(
            &ManuallyDrop::new(I::Loop {
                condition,
                target: 2,
            }),
            flags,
            read,
        )
    };
    assert_eq!(gate(Loop::NotEqual), Some(count != 1 && !zero));
    assert_eq!(gate(Loop::Equal), Some(count != 1 && zero));
    assert_eq!(gate(Loop::Always), Some(count != 1));
    assert_eq!(
        decision(
            &ManuallyDrop::new(I::Jcc {
                cond: Cond::Cxz,
                target: 2
            }),
            flags,
            read
        ),
        Some(count == 0)
    );
}

#[kani::proof]
fn byte_carry_and_sibling() {
    let (ax, n, subtract, carry, high): (u16, u8, bool, bool, bool) = kani::any();
    let r = if high { B::AH } else { B::AL };
    let dest = O::Reg8(r);
    let src = O::Imm8(n);
    let ins = ManuallyDrop::new(if subtract {
        I::Sbb { dest, src }
    } else {
        I::Adc { dest, src }
    });
    let reg = L::Register16(W::AX);
    let read = |l: &L| (*l == reg).then_some(u32::from(ax));
    let (changed, result) = evaluate(&ins, u8::from(carry) * 2, read).unwrap();
    let mut bytes = ax.to_le_bytes();
    let selected = &mut bytes[usize::from(high)];
    let delta = i16::from(n) + i16::from(carry);
    let sum = i16::from(*selected) + if subtract { -delta } else { delta };
    *selected = sum as u8;
    assert_eq!(result.flags & 2 != 0, !(0..256).contains(&sum));
    assert_eq!(
        replace(&reg, &changed, result.value, read),
        Some(u32::from(u16::from_le_bytes(bytes)))
    );
}
