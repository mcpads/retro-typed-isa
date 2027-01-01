//! Exact decisions over partial flags. Bit i of a set is a complete
//! assignment i = 8*N + 4*Z + 2*C + V. P/V occupies V on the Z80.
//! Select all compatible assignments before consulting the condition.
#[cfg(any(
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "huc6280",
    feature = "rp2a03",
    feature = "w65c816"
))]
mod compare_flags;
#[cfg(any(feature = "m68000-core", feature = "z80-core"))]
use crate::RegisterProfile;

const N: u16 = 0xff00;
const Z: u16 = 0xf0f0;
const C: u16 = 0xcccc;
const V: u16 = 0xaaaa;

fn consensus(
    truth: u16,
    n: Option<bool>,
    z: Option<bool>,
    c: Option<bool>,
    v: Option<bool>,
) -> Option<bool> {
    let states = |b: Option<bool>, plane: u16| match b {
        Some(true) => plane,
        Some(false) => !plane,
        None => u16::MAX,
    };
    let possible = states(n, N) & states(z, Z) & states(c, C) & states(v, V);
    assert_ne!(possible, 0);
    match (possible & truth != 0, possible & !truth != 0) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

// M68000PRM table 3-19. Pair complements are sets over all 16 states.
#[cfg(feature = "m68000-core")]
#[kani::proof]
fn ccr() {
    use m68000::{Condition::*, ConditionCode as F};
    let (n, z, c, v) = (kani::any(), kani::any(), kani::any(), kani::any());
    let (condition, truth) = [
        (True, u16::MAX),
        (False, 0),
        (High, !(C | Z)),
        (LowOrSame, C | Z),
        (CarryClear, !C),
        (CarrySet, C),
        (NotEqual, !Z),
        (Equal, Z),
        (OverflowClear, !V),
        (OverflowSet, V),
        (Plus, !N),
        (Minus, N),
        (GreaterOrEqual, !(N ^ V)),
        (LessThan, N ^ V),
        (GreaterThan, !(Z | (N ^ V))),
        (LessOrEqual, Z | (N ^ V)),
    ][kani::any::<usize>() & 15];
    let actual = crate::profiles::m68000::evaluate(condition, |f| match f {
        F::Negative => n,
        F::Zero => z,
        F::Carry => c,
        F::Overflow => v,
        F::Extend => panic!("X is not a condition input"),
    });
    assert_eq!(actual, consensus(truth, n, z, c, v));
}

#[cfg(feature = "m68000-core")]
#[kani::proof]
#[kani::unwind(5)]
fn cmpi() {
    use m68000::{
        AnalysisPoint, CodeLocation, ConditionCode as F, DataRegister::D0, EffectiveAddress,
        Immediate, Instruction, Location, Mc68000, OperandSize, PrivilegeMode,
    };
    let a: u32 = kani::any();
    let b: u32 = kani::any();
    let (size, immediate, x, y, half) = match kani::any::<u8>() {
        0 => (
            OperandSize::Byte,
            Immediate::Byte(b as u8),
            i64::from(a as i8),
            i64::from(b as i8),
            1i64 << 7,
        ),
        1 => (
            OperandSize::Word,
            Immediate::Word(b as u16),
            i64::from(a as i16),
            i64::from(b as i16),
            1i64 << 15,
        ),
        _ => (
            OperandSize::Long,
            Immediate::Long(b),
            i64::from(a as i32),
            i64::from(b as i32),
            1i64 << 31,
        ),
    };
    let op = Instruction::CompareImmediate {
        size,
        immediate,
        destination: EffectiveAddress::DataRegister(D0),
    };
    let at = AnalysisPoint::new(CodeLocation::new(0x1000), PrivilegeMode::User);
    let flag = |f| {
        Mc68000::constant(&op, &at, &Location::ConditionCode(f), |l| {
            (*l == Location::DataRegister {
                register: D0,
                byte_len: 4,
            })
            .then_some(a)
        })
        .unwrap()
    };
    let d = x - y;
    let neg = if d < -half { false } else { d < 0 || d >= half };
    let borrow = if (x < 0) == (y < 0) { x < y } else { x >= 0 };
    assert_eq!(flag(F::Negative), u32::from(neg));
    assert_eq!(flag(F::Carry), u32::from(borrow));
    assert_eq!(flag(F::Zero), u32::from(x == y));
    assert_eq!(flag(F::Overflow), u32::from(!(-half..half).contains(&d)));
}

// Zilog UM0080, JP cc,nn and CP. Observe the actual CP result through
// each of the eight conditions, including the polarity of P/V.
#[cfg(feature = "z80-core")]
#[kani::proof]
fn cp() {
    use z80::{AluOperation, ByteRegister, Condition as Q, Flag, Instruction, Location, Z80};
    let a: u8 = kani::any();
    let b: u8 = kani::any();
    let op = Instruction::AluImm(AluOperation::Cp, b);
    let d = i16::from(a as i8) - i16::from(b as i8);
    let mask: u8 = kani::any();
    let keep = |k: u8, value: bool| (mask & k != 0).then_some(value);
    let n = keep(8, (i16::from(a) - i16::from(b)).rem_euclid(256) >= 128);
    let z = keep(4, a == b);
    let c = keep(2, a < b);
    let v = keep(1, !(-128..128).contains(&d));
    let (condition, truth) = [
        (Q::Nz, !Z),
        (Q::Z, Z),
        (Q::Nc, !C),
        (Q::C, C),
        (Q::Po, !V),
        (Q::Pe, V),
        (Q::P, !N),
        (Q::M, N),
    ][kani::any::<usize>() & 7];
    let actual = crate::profiles::z80::evaluate(condition, |f| {
        let k = match f {
            Flag::Sign => 8,
            Flag::Zero => 4,
            Flag::Carry => 2,
            Flag::ParityOverflow => 1,
            _ => panic!("unexpected JP input"),
        };
        if mask & k == 0 {
            return None;
        }
        Z80::constant(&op, &0, &Location::Flag(f), |l| {
            (*l == Location::ByteRegister(ByteRegister::A)).then_some(u32::from(a))
        })
    });
    assert_eq!(actual, consensus(truth, n, z, c, v));
}
