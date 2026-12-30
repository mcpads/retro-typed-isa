//! CPU900H-44, -52, -77, -153, -155. Test the bit positions,
//! operand width and the bank-relative storage selection separately.
use super::{
    AnalysisPoint, Condition::*, Guard, I, L, M, OperandSize::*, R, Tlcs900H,
    arithmetic::logic_states, carry, test,
};
use ::tlcs900h::{
    CurrentBank::Known, GeneralRegister, RegisterEncoding, RegisterLocation, RegisterOperation,
};

#[kani::proof]
fn conditions_and_zero_to_carry() {
    let (s, z, c, v): (bool, bool, bool, bool) = kani::any();
    let state = u8::from(s) * 8 + u8::from(z) * 4 + u8::from(c) * 2 + u8::from(v);
    let direct = [false, s ^ v, (s ^ v) || z, c || z, v, s, z, c];
    let field = kani::any::<u8>() % 16;
    let cc = [
        False,
        LessThan,
        LessOrEqual,
        UnsignedLessOrEqual,
        ParityEvenOrOverflow,
        Minus,
        Zero,
        Carry,
        True,
        GreaterOrEqual,
        GreaterThan,
        UnsignedGreaterThan,
        ParityOddOrNoOverflow,
        Plus,
        NotZero,
        NotCarry,
    ][usize::from(field)];
    assert_eq!(
        test(cc, state),
        direct[usize::from(field & 7)] ^ (field >= 8)
    );
    let after = carry(M::ZeroToCarry, state).unwrap();
    assert_eq!(test(Carry, after), !z);
    assert_eq!(after & 13, state & 13);
}

#[kani::proof]
fn logical_parity() {
    let x: u32 = kani::any();
    let (byte, word): (bool, bool) = kani::any();
    let width = if byte {
        8
    } else if word {
        16
    } else {
        32
    };
    let mask = u32::MAX >> (32 - width);
    let value = x & mask;
    let states = logic_states(mask, x);
    let mut k = if value == 0 {
        4
    } else if value >= (1 << (width - 1)) {
        8
    } else {
        0
    };
    if width == 32 {
        assert_eq!(states, 3 << k);
    } else {
        // XOR-fold all result bits, including the high byte of a word.
        let p = value ^ (value >> 8);
        let p = p ^ (p >> 4);
        let p = p ^ (p >> 2);
        if (p ^ (p >> 1)) & 1 == 0 {
            k += 1;
        }
        assert_eq!(states, 1 << k);
    }
}

#[kani::proof]
fn previous_bank_count() {
    let bank = kani::any::<u8>() & 3;
    let (byte, here, previous): (bool, u32, u32) = kani::any();
    let point = AnalysisPoint::with_current_bank(0x2000, bank);
    let ins = I::Register(RegisterOperation {
        register: RegisterEncoding::Extended(GeneralRegister::new(0xd4).unwrap()),
        size: if byte { Byte } else { Word },
        instruction: R::DecrementJump(2),
    });
    let read = |l: &L| match *l {
        L::Register(RegisterLocation::Current {
            bank: Known(b),
            register,
            size: Long,
        }) if register.index() == 1 => {
            if b == bank {
                Some(here)
            } else if (b + 1) % 4 == bank {
                Some(previous)
            } else {
                None
            }
        }
        _ => None,
    };
    let after = if byte {
        (previous as u8).wrapping_sub(1) as u16
    } else {
        (previous as u16).wrapping_sub(1)
    };
    assert_eq!(Tlcs900H::branch_at(&ins, &point, 0, read), Some(after != 0));
    assert_eq!(
        Tlcs900H::branch_at(&ins, &AnalysisPoint::new(0x2000), 0, read),
        None
    );
}
