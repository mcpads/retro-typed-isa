//! A join receives two snapshots with the same register order. Test the
//! real merge with a symbolic concrete word and a shared entry state.
use super::{RegisterValue, RegisterValue::*, RegisterValues};

fn fact() -> RegisterValue<bool> {
    match kani::any::<u8>() & 3 {
        0 => Unknown,
        1 => Constant(kani::any()),
        2 => EntryOffset {
            base: kani::any(),
            offset: kani::any(),
        },
        _ => {
            let min: u32 = kani::any();
            let max: u32 = kani::any();
            kani::assume(min <= max);
            UnsignedRange { min, max }
        }
    }
}

#[kani::proof]
#[kani::unwind(4)]
fn join_retains_witnesses() {
    let a = [fact(), fact()];
    let b = [fact(), fact()];
    let snapshot = |v: [RegisterValue<bool>; 2]| RegisterValues(vec![(false, v[0]), (true, v[1])]);
    let joined = snapshot(a).join(&snapshot(b));
    let key: bool = kani::any();
    let pos = usize::from(key);
    let value = joined.get(&key);
    let entry: [u32; 2] = kani::any();
    let x: u32 = kani::any();
    let holds = |f| match f {
        Unknown => true,
        Constant(n) => x == n,
        EntryOffset { base, offset } => {
            let sum = i64::from(entry[usize::from(base)]) + i64::from(offset);
            i64::from(x) == sum.rem_euclid(1 << 32)
        }
        UnsignedRange { min, max } => min <= x && x <= max,
    };
    if holds(a[pos]) || holds(b[pos]) {
        assert!(holds(value));
    }
    if a[pos] == b[pos] {
        assert_eq!(value, a[pos]);
    } else {
        assert_eq!(value, Unknown);
    }
}
