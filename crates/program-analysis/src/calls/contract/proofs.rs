use super::{Contract, RegisterValue::*, RegisterValues, within};

#[kani::proof]
fn all_arguments() {
    let lo: u32 = kani::any();
    let hi: u32 = kani::any();
    let min: u32 = kani::any();
    let max: u32 = kani::any();
    kani::assume(lo <= hi && min <= max);
    let accepts = |v| within::<u8>(&v, &(lo..=hi));
    let have = UnsignedRange { min, max };
    if accepts(have) {
        let x: u32 = kani::any();
        assert!(x < min || max < x || (lo <= x && x <= hi));
    } else {
        // A failed subset check must have a concrete counterexample.
        assert!(min < lo || max > hi);
    }
    assert!(!accepts(Unknown));
    assert!(!accepts(EntryOffset { base: 0, offset: 0 }));
}

#[cfg(feature = "psx-r3000a-core")]
#[kani::proof]
#[kani::unwind(5)]
fn parallel_returns() {
    use psx_r3000a::{Location::Gpr, PsxR3000A, Register as R};
    let (a, b, r) = (Gpr(R::V0), Gpr(R::V1), Gpr(R::S0));
    let x: u32 = kani::any();
    let y: u32 = kani::any();
    let d: i32 = kani::any();
    let preserve: bool = kani::any();
    let saved = [r];
    let claims = [
        (a, EntryOffset { base: b, offset: d }),
        (b, EntryOffset { base: a, offset: 0 }),
    ];
    let contract = Contract {
        returns: &claims,
        preserves: if preserve { &saved } else { &[] },
        ..Contract::default()
    };
    let input = RegisterValues::new(vec![
        (a, Constant(x)),
        (b, Constant(y)),
        (r, EntryOffset { base: r, offset: 0 }),
    ]);
    let out = contract.apply::<PsxR3000A>(16, &input).unwrap();
    let sum = (i64::from(y) + i64::from(d)).rem_euclid(1i64 << 32);
    assert_eq!(out.get(&a), Constant(sum as u32));
    assert_eq!(out.get(&b), Constant(x));
    assert_eq!(
        out.get(&r),
        if preserve {
            EntryOffset { base: r, offset: 0 }
        } else {
            Unknown
        }
    );
}

#[cfg(feature = "allegrex-core")]
#[kani::proof]
#[kani::unwind(5)]
fn summarized_slot() {
    use crate::RegisterProfile;
    use allegrex::{
        Allegrex, AnalysisPoint, GeneralRegister as R, Instruction, Location::GeneralRegister as G,
        LogicalImmediateOperation as Op, VfpuPrefixState,
    };
    let (x, y, arg, result): (u32, u16, u32, u32) = kani::any();
    let behavior = kani::any::<u8>() % 3;
    let reg = G(R::V0);
    let point = AnalysisPoint::new(0x1014, VfpuPrefixState::inactive());
    let slot = Instruction::LogicalImmediate {
        operation: Op::ExclusiveOr,
        source: R::V0,
        destination: R::V0,
        immediate: y,
    };
    let value = Allegrex::value(&slot, &point, &reg, |l| {
        if *l == reg { Constant(x) } else { Unknown }
    });
    let at_call = RegisterValues::new(vec![(reg, value)]);
    let requirements = [(reg, arg..=arg)];
    let saved = [reg];
    let outputs = [(reg, Constant(result))];
    let contract = Contract {
        requires: if behavior == 0 { &requirements } else { &[] },
        preserves: if behavior == 1 { &saved } else { &[] },
        returns: if behavior == 2 { &outputs } else { &[] },
        ..Contract::default()
    };
    let actual = contract.apply::<Allegrex>(0x2000, &at_call);
    let argument = x ^ u32::from(y);
    if behavior == 0 && arg != argument {
        assert!(matches!(actual,Err(super::Violation::Argument(0x2000,r)) if r == reg));
    } else {
        let expected = match behavior {
            0 => Unknown,
            1 => Constant(argument),
            _ => Constant(result),
        };
        assert!(actual.unwrap().get(&reg) == expected);
    }
}
