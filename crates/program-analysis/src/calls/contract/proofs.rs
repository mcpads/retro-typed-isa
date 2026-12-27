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

#[cfg(feature = "psx-r3000a")]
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
    let input = RegisterValues(vec![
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
