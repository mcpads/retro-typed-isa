//! The entry LR is distinct from a new BL continuation. A callee can
//! preserve the new continuation but cannot resurrect the caller's LR.
use super::super::state::Value;
use super::*;

#[kani::proof]
fn return_state() {
    let current = if kani::any() { Mode::Arm } else { Mode::Thumb };
    let expected = match kani::any::<u8>() {
        0 => Mode::Arm,
        1 => Mode::Thumb,
        _ => Mode::Unknown,
    };
    let origin = kani::any::<bool>().then(|| Value::Entry(R::new(kani::any::<u8>() & 15).unwrap()));
    let exchange: bool = kani::any();
    let state_ok = match expected {
        Mode::Arm => current == Mode::Arm || exchange,
        Mode::Thumb => current == Mode::Thumb || exchange,
        Mode::Unknown => false,
    };
    let original = origin == Some(Value::Entry(R::LINK));
    assert_eq!(
        returned(origin, expected, current, exchange).is_ok(),
        original && state_ok
    );
}

#[kani::proof]
#[kani::unwind(4)]
fn link_overwrite() {
    let r = R::new(4).unwrap();
    let from = if kani::any() { Mode::Arm } else { Mode::Thumb };
    let preserve: bool = kani::any();
    let mut state = Frame::new(&[r, R::LINK]);
    let depth = kani::any();
    state.reserve(depth).unwrap();
    assert!(
        matches!(call(&mut state, from), Ok(Effect::Call { record: 0, returns }) if returns == from)
    );
    state.forget(|reg| reg == r && !preserve);
    assert_eq!(state.get(R::LINK), None);
    assert_eq!(state.get(r), preserve.then_some(Value::Entry(r)));
    assert_eq!(state.depth, depth);
}
