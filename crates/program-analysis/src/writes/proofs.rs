//! A declaration is a set of disjoint symbolic keys. Each execution
//! either has or has not already written the required value at each key.
use super::{Error, RequiredWrites};

#[kani::proof]
#[kani::unwind(4)]
fn declaration() {
    let a: u16 = kani::any();
    let b: u16 = kani::any();
    let x: u32 = kani::any();
    let y: u32 = kani::any();
    let plan = [(a, x), (b, y)];
    let out = RequiredWrites::new(&plan);
    if a == b {
        assert_eq!(out, Err(Error::Duplicate(a)));
    } else {
        let mut out = out.unwrap();
        assert!(out.is_untouched());
        let key: u16 = kani::any();
        let value: u32 = kani::any();
        let result = out.record(key, value);
        if key != a && key != b {
            assert_eq!(result, Err(Error::Unexpected(key)));
        } else {
            let want = if key == a { x } else { y };
            if want != value {
                assert_eq!(result, Err(Error::Value(key, want, value)));
            } else {
                assert_eq!(result, Ok(()));
                assert_eq!(
                    out.complete(),
                    Err(Error::Missing(if key == a { b } else { a }))
                );
                assert_eq!(out.record(key, value), Err(Error::Repeated(key)));
            }
        }
        assert_eq!(out.is_untouched(), result.is_err());
    }
}

#[kani::proof]
#[kani::unwind(4)]
fn arrivals() {
    let values: [u32; 2] = kani::any();
    let outputs = [(0u8, values[0]), (1u8, values[1])];
    let a: [bool; 2] = kani::any();
    let b: [bool; 2] = kani::any();
    let path = |done: [bool; 2]| {
        let mut state = RequiredWrites::new(&outputs).unwrap();
        if done[0] {
            state.record(0, values[0]).unwrap();
        }
        if done[1] {
            state.record(1, values[1]).unwrap();
        }
        state
    };
    let mut joined = path(a).join(&path(b)).unwrap();
    assert_eq!(joined.is_untouched(), !(a[0] || a[1] || b[0] || b[1]));
    assert_eq!(joined.complete().is_ok(), a[0] && a[1] && b[0] && b[1]);
    let i = usize::from(kani::any::<bool>());
    let v: u32 = kani::any();
    let before = joined.clone();
    let admitted = joined.record(i as u8, v).is_ok();
    assert_eq!(admitted, !a[i] && !b[i] && v == values[i]);
    if admitted {
        assert_eq!(joined.complete().is_ok(), a[1 - i] && b[1 - i]);
    } else {
        assert_eq!(joined, before);
    }
}

// The diagnostic on a rejected write is a separate API observation.
#[kani::proof]
#[kani::unwind(3)]
fn repeat_before_value() {
    let value: u32 = kani::any();
    let plan = [(7u8, value)];
    let empty = RequiredWrites::new(&plan).unwrap();
    let mut used = empty.clone();
    used.record(7, value).unwrap();
    let other = if kani::any() { &empty } else { &used };
    let mut merged = used.join(other).unwrap();
    assert_eq!(merged.record(7, kani::any()), Err(Error::Repeated(7)));
}
