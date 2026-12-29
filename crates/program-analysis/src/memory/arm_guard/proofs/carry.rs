//! Compare exact, widened mathematical results with the real flag
//! transfer. In particular, RRX cannot choose a different C from ADC.
use super::{condition, taken};
use crate::memory::arm_guard::Step;
use arm7tdmi::{ArmInstruction, DataOperation, ImmediateShift, Operand2, Register, ShiftKind};

fn flags(word: u32, carry: bool, overflow: bool) -> u8 {
    8 * u8::from(word >= 1 << 31)
        + 4 * u8::from(word == 0)
        + 2 * u8::from(carry)
        + u8::from(overflow)
}

fn arithmetic(code: u8, a: u32, b: u32, carry: bool) -> u8 {
    let exact = |x: i64, y: i64| match code {
        0 => x + y + i64::from(carry),
        1 => x - y - i64::from(!carry),
        _ => y - x - i64::from(!carry),
    };
    let unsigned = exact(i64::from(a), i64::from(b));
    let signed = exact(i64::from(a as i32), i64::from(b as i32));
    let c = if code == 0 {
        unsigned >= 1 << 32
    } else {
        unsigned >= 0
    };
    flags(unsigned as u32, c, i32::try_from(signed).is_err())
}

#[kani::proof]
#[kani::unwind(17)]
fn carry_consumers() {
    let [a, b]: [u32; 2] = kani::any();
    let before: u16 = kani::any();
    let cc = condition();
    let rotate: bool = kani::any();
    let op = kani::any::<u8>() % 3;
    let first = Register::new(0).unwrap();
    let other = Register::new(2).unwrap();
    let i = ArmInstruction::DataProcessing {
        condition: cc,
        operation: match op {
            0 => DataOperation::AddWithCarry,
            1 => DataOperation::SubtractWithCarry,
            _ => DataOperation::ReverseSubtractWithCarry,
        },
        set_flags: true,
        destination: Register::new(3).unwrap(),
        first,
        second: Operand2::Register {
            register: other,
            shift: if rotate {
                ImmediateShift::RotateRightExtended
            } else {
                ImmediateShift::LogicalLeft(0)
            },
        },
    };
    let read = |r| {
        if r == first {
            Some(a)
        } else if r == other {
            Some(b)
        } else {
            None
        }
    };
    let mut step = Step::new(cc, Some(i), read, |_| true);
    step.before = before;

    let mut expected = 0;
    for old in 0..16u8 {
        if before & (1 << old) == 0 {
            continue;
        }
        let c = old & 2 != 0;
        let rhs = if rotate {
            ((u64::from(c) * 0x1_0000_0000 + u64::from(b)) / 2) as u32
        } else {
            b
        };
        let new = if taken(cc, old) {
            arithmetic(op, a, rhs, c)
        } else {
            old
        };
        expected |= 1 << new;
    }
    assert_eq!(step.after(), expected);
}

// Check data and carry as a single 33-bit quantity. Sign extend before
// ASR, duplicate the word for ROR and concatenate C above Rm for RRX.
fn slide(x: u32, c: bool, kind: u8, amount: u8, by_register: bool) -> (u32, bool) {
    if amount == 0 && (by_register || kind == 0) {
        return (x, c);
    }
    let wide = u64::from(x);
    let n = if amount == 0 { 32 } else { amount };
    let window = match kind {
        0 => {
            let product = (wide << n.min(33)) & 0x1_ffff_ffff;
            return (product as u32, product > u64::from(u32::MAX));
        }
        1 => (2 * wide + u64::from(c)) >> n.min(33),
        2 => ((2 * i64::from(x as i32) + i64::from(c)) >> n.min(33)) as u64,
        _ if amount == 0 => (u64::from(c) << 32) | wide,
        _ => ((wide << 32) | wide) >> ((n - 1) % 32),
    };
    ((window >> 1) as u32, window & 1 == 1)
}

#[kani::proof]
fn shifted_move() {
    let [x, rs]: [u32; 2] = kani::any();
    let old = kani::any::<u8>() & 15;
    let cc = condition();
    let by_register: bool = kani::any();
    let code = kani::any::<u8>() & 3;
    let register = Register::new(2).unwrap();
    let counter = Register::new(5).unwrap();
    let count = if by_register {
        rs as u8
    } else {
        (rs & 31) as u8
    };
    let second = if by_register {
        Operand2::RegisterShift {
            register,
            kind: match code {
                0 => ShiftKind::LogicalLeft,
                1 => ShiftKind::LogicalRight,
                2 => ShiftKind::ArithmeticRight,
                _ => ShiftKind::RotateRight,
            },
            amount: counter,
        }
    } else {
        Operand2::Register {
            register,
            shift: match (code, count) {
                (0, n) => ImmediateShift::LogicalLeft(n),
                (1, 0) => ImmediateShift::LogicalRight(32),
                (1, n) => ImmediateShift::LogicalRight(n),
                (2, 0) => ImmediateShift::ArithmeticRight(32),
                (2, n) => ImmediateShift::ArithmeticRight(n),
                (_, 0) => ImmediateShift::RotateRightExtended,
                (_, n) => ImmediateShift::RotateRight(n),
            },
        }
    };
    let i = ArmInstruction::DataProcessing {
        condition: cc,
        operation: DataOperation::Move,
        set_flags: true,
        destination: Register::new(3).unwrap(),
        first: Register::new(0).unwrap(),
        second,
    };
    let read = |r| {
        if r == register {
            Some(x)
        } else if r == counter {
            Some(rs)
        } else {
            None
        }
    };
    let mut step = Step::new(cc, Some(i), read, |_| true);
    step.before = 1 << old;
    let (word, c) = slide(x, old & 2 != 0, code, count, by_register);
    let expected = if taken(cc, old) {
        flags(word, c, old & 1 != 0)
    } else {
        old
    };
    assert_eq!(step.after(), 1 << expected);
}
