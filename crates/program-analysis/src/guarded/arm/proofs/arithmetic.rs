//! DDI 0100I A4 and A7. Derive unsigned carry and signed overflow
//! from wider mathematical intervals. Profile flag write sets are
//! inputs here. The public comparison checks the actual profiles.
use super::{Condition, IRQ, Register, executed_flags, product};
use crate::memory::arm_guard::thumb;
use arm7tdmi::{
    ArmInstruction as A, Flag, Location, LowRegister, ThumbAluOperation as Op,
    ThumbInstruction as I,
};

fn reg(n: u8) -> Register {
    Register::new(n).unwrap()
}

#[kani::proof]
fn thumb_carry_and_comparisons() {
    let [a, b]: [u32; 2] = kani::any();
    let f = kani::any::<u8>() & 15;
    let c = i64::from(f & 2 != 0);
    let choice = kani::any::<u8>() % 5;
    let ins = I::Alu {
        operation: match choice {
            0 => Op::AddWithCarry,
            1 => Op::SubtractWithCarry,
            2 => Op::Negate,
            3 => Op::Compare,
            _ => Op::CompareNegative,
        },
        destination: LowRegister::new(0).unwrap(),
        source: LowRegister::new(1).unwrap(),
    };
    let read = |r| {
        if r == reg(0) {
            Some(a)
        } else if r == reg(1) {
            Some(b)
        } else {
            None
        }
    };
    let exact = |x: i64, y: i64| match choice {
        0 => x + y + c,
        1 => x - y - (1 - c),
        2 => -y,
        3 => x - y,
        _ => x + y,
    };
    let unsigned = exact(i64::from(a), i64::from(b));
    let signed = exact(i64::from(a as i32), i64::from(b as i32));
    let w = unsigned as u32;
    let carry = if choice == 0 || choice == 4 {
        unsigned >= 1 << 32
    } else {
        unsigned >= 0
    };
    let bits = 8 * u8::from(w >= 1 << 31)
        + 4 * u8::from(w == 0)
        + 2 * u8::from(carry)
        + u8::from(i32::try_from(signed).is_err());
    if choice < 3 {
        assert_eq!(thumb::word(ins, f, read), Some(w));
    }
    assert_eq!(thumb::flags(Some(ins), f, read, |_| true), 1 << bits);
}

#[kani::proof]
fn thumb_product_flags() {
    let [a, b]: [u32; 2] = kani::any();
    let f = kani::any::<u8>() & 15;
    let v5: bool = kani::any();
    let ins = I::Alu {
        operation: Op::Multiply,
        destination: LowRegister::new(0).unwrap(),
        source: LowRegister::new(1).unwrap(),
    };
    let read = |r| {
        if r == reg(0) {
            Some(a)
        } else if r == reg(1) {
            Some(b)
        } else {
            None
        }
    };
    let w = (u64::from(a) * u64::from(b)) as u32;
    let base = 8 * u8::from(w >= 1 << 31) + 4 * u8::from(w == 0) + (f & 1);
    let expected = if v5 {
        1u16 << (base + (f & 2))
    } else {
        5u16 << base
    };
    assert_eq!(thumb::word(ins, f, read), Some(w));
    assert_eq!(
        thumb::flags(Some(ins), f, read, |l| matches!(
            l,
            Flag::Negative | Flag::Zero
        ) || (!v5 && l == Flag::Carry)),
        expected
    );
}

// Multiplication by -1, 1 or 65536 also exercises a carry across the
// word boundary, sign extension and addend wrap. The other operand and
// both accumulator halves are unrestricted.
#[kani::proof]
#[kani::unwind(4)]
fn long_product_accumulator() {
    let [a, lo, hi]: [u32; 3] = kani::any();
    let b = match kani::any::<u8>() % 3 {
        0 => u32::MAX,
        1 => 1,
        _ => 65536,
    };
    let signed: bool = kani::any();
    let accumulate: bool = kani::any();
    let set_flags: bool = kani::any();
    let v5: bool = kani::any();
    let f = kani::any::<u8>() & 15;
    let ins = A::MultiplyLong {
        condition: Condition::Always,
        signed,
        accumulate,
        set_flags,
        destination_low: reg(2),
        destination_high: reg(3),
        multiplicand: reg(0),
        multiplier: reg(1),
    };
    let read = |r: Register| [a, b, lo, hi].get(usize::from(r.index())).copied();
    let value = |x: u32| {
        if signed && x >= 1 << 31 {
            i128::from(x) - (1 << 32)
        } else {
            i128::from(x)
        }
    };
    let old = if accumulate {
        i128::from(hi) * (1 << 32) + i128::from(lo)
    } else {
        0
    };
    let pair = (value(a) * value(b) + old) as u64;
    let result = product(&ins, read).unwrap();
    let dest = |n| Location::Register(IRQ.register_location(reg(n)));
    assert_eq!(result.word(&IRQ, &dest(2)), Some(pair as u32));
    assert_eq!(result.word(&IRQ, &dest(3)), Some((pair >> 32) as u32));
    let nz = 8 * u8::from(pair >= 1 << 63) + 4 * u8::from(pair == 0);
    let expected = if !set_flags {
        1u16 << f
    } else if v5 {
        1u16 << (nz + (f & 3))
    } else {
        15u16 << nz
    };
    let writes = |l| set_flags && (!v5 || matches!(l, Flag::Negative | Flag::Zero));
    assert_eq!(executed_flags(Some(ins), f, read, writes), expected);
}

// DDI 0100I A3.2, A7.1.13. The even codes select seven predicates.
// Bit zero inverts the answer. The encoded offset -1 is special here
// because the taken target and the next instruction coincide.
#[kani::proof]
#[kani::unwind(4)]
fn thumb_branch_edges() {
    use crate::guarded::{Guard, Key};
    use arm7tdmi::{AnalysisPoint, Arm7TdmiThumb as T, ProcessorMode, decode_thumb_bytes};
    let cc = kani::any::<u8>() % 14;
    let offset: i8 = kani::any();
    let flags = kani::any::<u8>() & 15;
    let n = flags >= 8;
    let z = flags & 4 != 0;
    let c = flags & 2 != 0;
    let v = flags & 1 != 0;
    let even = [z, c, n, v, c && !z, n == v, !z && n == v];
    let expected = even[usize::from(cc / 2)] != (cc & 1 != 0);
    let ins = decode_thumb_bytes(&[offset as u8, 0xd0 + cc]).unwrap();
    let I::ConditionalBranch { displacement, .. } = ins else {
        panic!("expected a Thumb conditional branch");
    };
    assert_eq!(displacement, 2 * i16::from(offset));
    assert!(T::executes(&ins, flags));
    let branch = T::taken(&ins, flags);
    assert_eq!(branch, Some(expected));
    #[cfg(feature = "arm946e-s")]
    {
        use arm946e_s::{Arm946EsThumb as E, ThumbInstruction::Armv4T};
        assert!(E::executes(&Armv4T(ins), flags));
        assert_eq!(E::taken(&Armv4T(ins), flags), Some(expected));
    }
    let point = |pc| AnalysisPoint::thumb(pc, ProcessorMode::Irq);
    let next = point(0x0300_0002);
    let jump = point((0x0300_0004 + 2 * i32::from(offset)) as u32);
    let key = Key {
        flags,
        pending: None,
    };
    let edge = |to| {
        key.successor(
            flags,
            branch,
            crate::guarded::Edge::Direct,
            Some(&jump),
            Some(&next),
            to,
        )
    };
    assert_eq!(edge(&jump), (expected || offset == -1).then_some(key));
    assert_eq!(edge(&next), (!expected || offset == -1).then_some(key));
}
