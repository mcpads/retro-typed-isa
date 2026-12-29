//! ARM DDI 0100I A3.2 and A4. Use signed and unsigned order, widened
//! arithmetic and single concrete flag assignments as independent oracles.
use super::*;
use Condition::*;
use arm7tdmi::{DataOperation, ImmediateShift, Operand2};

fn condition() -> Condition {
    let index = kani::any::<usize>();
    kani::assume(index < 15);
    [
        Equal,
        NotEqual,
        CarrySet,
        CarryClear,
        Negative,
        PositiveOrZero,
        Overflow,
        NoOverflow,
        UnsignedHigher,
        UnsignedLowerOrSame,
        SignedGreaterOrEqual,
        SignedLessThan,
        SignedGreaterThan,
        SignedLessOrEqual,
        Always,
    ][index]
}

fn taken(cc: Condition, flags: u8) -> bool {
    let n = flags & 8 != 0;
    let z = flags & 4 != 0;
    let c = flags & 2 != 0;
    let v = flags & 1 != 0;
    match cc {
        Equal => z,
        NotEqual => !z,
        CarrySet => c,
        CarryClear => !c,
        Negative => n,
        PositiveOrZero => !n,
        Overflow => v,
        NoOverflow => !v,
        UnsignedHigher => c && !z,
        UnsignedLowerOrSame => !c || z,
        SignedGreaterOrEqual => n == v,
        SignedLessThan => n != v,
        SignedGreaterThan => !z && n == v,
        SignedLessOrEqual => z || n != v,
        Always => true,
    }
}

#[kani::proof]
#[kani::unwind(17)]
fn guard_consensus() {
    let cc = condition();
    let states: u16 = kani::any();
    let mut yes = false;
    let mut no = false;
    for f in 0..16 {
        if states & (1 << f) != 0 {
            if taken(cc, f) {
                yes = true;
            } else {
                no = true;
            }
        }
    }
    let mut step = Step::new(cc, None, |_| None, |_| false);
    step.before = states;
    assert_eq!(step.executes(), (yes != no).then_some(yes));
    assert_eq!(step.requires_check(), states == 0 || yes);
}

#[kani::proof]
fn cmp_store() {
    let a: u32 = kani::any();
    let b: u32 = kani::any();
    let r0 = Register::new(0).unwrap();
    let r2 = Register::new(2).unwrap();
    let cmp = ArmInstruction::DataProcessing {
        condition: Always,
        operation: DataOperation::Compare,
        set_flags: true,
        destination: r0,
        first: r0,
        second: Operand2::Register {
            register: r2,
            shift: ImmediateShift::LogicalLeft(0),
        },
    };
    let read = |r| {
        if r == r0 {
            Some(a)
        } else if r == r2 {
            Some(b)
        } else {
            None
        }
    };
    let mut producer = Step::new(cmp.condition(), Some(cmp), read, |_| true);
    producer.before = u16::MAX;
    let cc = condition();
    let mut store = Step::new(cc, None, |_| None, |_| false);
    store.before = producer.after();

    let x = i64::from(a as i32);
    let y = i64::from(b as i32);
    let negative = (x - y).rem_euclid(1 << 32) >= 1 << 31;
    let overflow = !(i64::from(i32::MIN)..=i64::from(i32::MAX)).contains(&(x - y));
    let expected = match cc {
        Equal => a == b,
        NotEqual => a != b,
        CarrySet => a >= b,
        CarryClear => a < b,
        Negative => negative,
        PositiveOrZero => !negative,
        Overflow => overflow,
        NoOverflow => !overflow,
        UnsignedHigher => a > b,
        UnsignedLowerOrSame => a <= b,
        SignedGreaterOrEqual => x >= y,
        SignedLessThan => x < y,
        SignedGreaterThan => x > y,
        SignedLessOrEqual => x <= y,
        Always => true,
    };
    assert_eq!(store.executes(), Some(expected));
    assert_eq!(store.requires_check(), expected);
}

// Every subset of clobbered flags, including a producer which is skipped.
// Which final states arise from a single incoming assignment?
#[kani::proof]
fn conditional_clobber() {
    let old = kani::any::<u8>() & 15;
    let new = kani::any::<u8>() & 15;
    let mask = kani::any::<u8>() & 15;
    let cc = condition();
    let writes = |flag| match flag {
        Flag::Negative => mask & 8 != 0,
        Flag::Zero => mask & 4 != 0,
        Flag::Carry => mask & 2 != 0,
        Flag::Overflow => mask & 1 != 0,
        Flag::Saturation => false,
    };
    let mut producer = Step::new(cc, None, |_| None, writes);
    producer.before = 1 << old;
    let same = if taken(cc, old) {
        (old ^ new) & !mask == 0
    } else {
        old == new
    };
    assert_eq!(producer.after() & (1 << new) != 0, same);
}

#[kani::proof]
fn tst_immediate() {
    let a: u32 = kani::any();
    let imm: u8 = kani::any();
    let rotate = kani::any::<u8>() & 30;
    let old = kani::any::<u8>() & 15;
    let cc = condition();
    let r0 = Register::new(0).unwrap();
    let tst = ArmInstruction::DataProcessing {
        condition: cc,
        operation: DataOperation::Test,
        set_flags: true,
        destination: r0,
        first: r0,
        second: Operand2::Immediate(arm7tdmi::RotatedImmediate::new(imm, rotate).unwrap()),
    };
    let mut step = Step::new(tst.condition(), Some(tst), |_| Some(a), |_| true);
    step.before = 1 << old;
    let pair = u64::from(imm) * 0x1_0000_0001;
    let b = (pair >> rotate) as u32;
    let word = a & b;
    let carry = if rotate == 0 {
        old & 2 != 0
    } else {
        b >= 1 << 31
    };
    let new =
        8 * u8::from(word >= 1 << 31) + 4 * u8::from(word == 0) + 2 * u8::from(carry) + (old & 1);
    let expected = if taken(cc, old) { new } else { old };
    assert_eq!(step.after(), 1 << expected);
}

// For the remaining arithmetic producers, compare with a 33-bit unsigned
// sum (or biased difference) and the exact signed mathematical result.
#[kani::proof]
fn arithmetic_flags() {
    let a: u32 = kani::any();
    let b: u32 = kani::any();
    let old = kani::any::<u8>() & 15;
    let cc = condition();
    let (operation, x, y, add, dest) = match kani::any::<u8>() & 3 {
        0 => (DataOperation::Subtract, a, b, false, 3),
        1 => (DataOperation::ReverseSubtract, b, a, false, 3),
        2 => (DataOperation::Add, a, b, true, 3),
        _ => (DataOperation::CompareNegative, a, b, true, 0),
    };
    let first = Register::new(0).unwrap();
    let second = Register::new(2).unwrap();
    let instruction = ArmInstruction::DataProcessing {
        condition: cc,
        operation,
        set_flags: true,
        destination: Register::new(dest).unwrap(),
        first,
        second: Operand2::Register {
            register: second,
            shift: ImmediateShift::LogicalLeft(0),
        },
    };
    let read = |r| {
        if r == first {
            Some(a)
        } else if r == second {
            Some(b)
        } else {
            None
        }
    };
    let mut step = Step::new(instruction.condition(), Some(instruction), read, |_| true);
    step.before = 1 << old;
    let wide = u64::from(x)
        + if add {
            u64::from(y)
        } else {
            (1 << 32) - u64::from(y)
        };
    let word = wide % (1 << 32);
    let rhs = i64::from(y as i32);
    let exact = i64::from(x as i32) + if add { rhs } else { -rhs };
    let overflow = exact < -(1 << 31) || exact >= (1 << 31);
    let new = 8 * u8::from(word >= 1 << 31)
        + 4 * u8::from(word == 0)
        + 2 * u8::from(wide >= 1 << 32)
        + u8::from(overflow);
    let expected = if taken(cc, old) { new } else { old };
    assert_eq!(step.after(), 1 << expected);
}

mod carry;
