//! NEC A13761EJ1V0UM00 p. 15. Only five level bits participate.
use super::*;

#[kani::proof]
fn prepare_level() {
    let raw: u8 = kani::any();
    let normalized = normalized_level(raw);
    assert_eq!(normalized.is_some(), raw >= 32);
    assert_eq!(normalized.unwrap_or(raw), raw % 32);
}
