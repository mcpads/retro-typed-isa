//! Arithmetic independent of the symbolic tags. Concrete address placement
//! and explicit byte membership are the oracles for the relative frame.
use super::{
    Contract, frame, stack,
    values::{self, Value},
};

#[kani::proof]
fn depth_and_ownership() {
    let (before, n, args): (u32, i16, u32) = kani::any();
    let sp_after = i64::from(n) - i64::from(before);
    let total = i64::from(args) - sp_after;
    let actual = frame::adjust(before, n, args);
    assert_eq!(
        actual.is_some(),
        sp_after <= 0 && total <= i64::from(u32::MAX)
    );
    if let Some(depth) = actual {
        assert_eq!(sp_after, -i64::from(depth));
    }
}

#[kani::proof]
fn slot_address() {
    let value: u64 = kani::any();
    let (high, low) = (value >> 32, value % 0x1_0000_0000);
    assert_eq!(frame::address(value, true), low);
    assert_eq!(frame::address(value, false), high * 0x1_0000_0000 + low);
}

#[kani::proof]
fn input_interval() {
    let (first, last, n): (u64, u64, u64) = kani::any();
    kani::assume(first <= n && n <= last);
    let signed: bool = kani::any();
    let restored = |v: u64| {
        if signed {
            i64::from(v as i32) as u64
        } else {
            u64::from(v as u32)
        }
    };
    if values::fits(first, last, signed) {
        assert_eq!(restored(n), n);
    } else {
        // Both endpoints can be fixed points with a hole between them.
        let hole = 0x8000_0000;
        assert!(
            restored(first) != first
                || restored(last) != last
                || (first <= hole && hole <= last && restored(hole) != hole)
        );
    }
}

// All offsets reachable from a u32 frame below entry or an argument
// area above it. Include both extremes without assuming an i32 displacement.
fn relative_offset() -> i64 {
    let offset: i64 = kani::any();
    let bound = i64::from(u32::MAX);
    kani::assume(-bound <= offset && offset <= bound);
    offset
}

#[kani::proof]
#[kani::unwind(10)]
fn saved_bytes() {
    let length: u32 = kani::any();
    let size: u8 = kani::any();
    kani::assume(1 <= size && size <= 8);
    let at = relative_offset();
    let start = relative_offset();
    let mut intact = true;
    for i in 0..size {
        let relative = at + i64::from(i) - start;
        if relative >= 0 && relative < i64::from(length) {
            intact = false;
        }
    }
    assert_eq!(
        stack::separate(at, size, start, start + i64::from(length)),
        intact
    );
}

#[kani::proof]
fn placed_stack_operand() {
    let (depth, args, disp): (u32, u32, i16) = kani::any();
    let alignment: u32 = kani::any();
    kani::assume(alignment >= 4 && alignment.is_power_of_two());
    let size = match kani::any::<u8>() {
        0 => 1u8,
        1 => 2,
        2 => 4,
        3 => 8,
        _ => 16,
    };
    // Large aligned origin leaves room for both signed disp extremes
    // and the maximum u32 frame on either side. No host wrap is used.
    let origin = 0x2_0000_0000i64;
    let sp = origin - i64::from(depth);
    let effective = sp + i64::from(disp);
    let first = if size == 16 {
        effective / 16 * 16
    } else {
        effective
    };
    let last = first + i64::from(size) - 1;
    let address_ok = first >= sp && last < origin + i64::from(args);
    let bits = u32::from(size) - 1;
    let aligned = first as u32 & bits == 0 && alignment & bits == 0;
    let got = stack::start(depth, args, alignment, disp, size);
    assert_eq!(got.is_some(), aligned && address_ok);
    if let Some(at) = got {
        assert_eq!(origin + at, first);
    }
}

#[cfg(feature = "vr4300")]
#[kani::proof]
#[kani::unwind(3)]
fn vr_word_return() {
    use vr4300::GeneralRegister as R;
    let word: bool = kani::any();
    let incoming: u64 = kani::any();
    let restored = i64::from(incoming as i32) as u64;
    kani::assume(!word || incoming == restored);
    let inputs = [R::RA];
    let contract = Contract {
        word_inputs: if word { &inputs } else { &[] },
        ..Default::default()
    };
    let after = Value::Entry(R::RA).load(4, true, &contract);
    assert_eq!(after.returns_to_caller(), word);
    if after.returns_to_caller() {
        assert_eq!(restored, incoming);
    }
    assert_eq!(after.matches_entry(R::RA, &contract), word);
    let literal = Value::constant(incoming).load(4, true, &contract);
    assert_eq!(literal.exact(&contract), Some(restored));
}

#[cfg(feature = "r5900")]
#[kani::proof]
#[kani::unwind(3)]
fn ee_word_return() {
    use r5900::GeneralRegister as R;
    let signed: bool = kani::any();
    let (entry, other): (u64, u64) = kani::any();
    let contract = Contract::default();
    let after = Value::Entry(R::RA).load(4, signed, &contract);
    let unrelated = Value::Entry(R::T0).load(4, signed, &contract);
    assert!(after.returns_to_caller() && !unrelated.returns_to_caller());
    assert!(!after.matches_entry(R::RA, &contract));
    let from = |v| {
        Value::constant(v)
            .load(4, signed, &contract)
            .exact(&contract)
            .unwrap()
    };
    assert_eq!(from(entry) as u32, entry as u32);
    assert_eq!(from(entry) == from(other), entry as u32 == other as u32);
    assert_eq!(
        from(entry) >> 32,
        if signed && (entry as i32) < 0 {
            0xffff_ffff
        } else {
            0
        }
    );
}

// Pick any one byte by significance from the requested low subword.
// It must be the very same physical byte in the original store.
#[kani::proof]
fn subword_placement() {
    let (width, part, i): (u8, u8, u8) = kani::any();
    kani::assume(i < part && part <= width && width <= 8);
    let byte = |n: u8, little: bool| if little { i } else { n - 1 - i };
    let little: bool = kani::any();
    let start = relative_offset();
    let address = stack::low_at(start, width, part, little);
    assert_eq!(
        address + i64::from(byte(part, little)),
        start + i64::from(byte(width, little))
    );
}

#[cfg(feature = "r5900")]
#[kani::proof]
#[kani::unwind(3)]
fn ee_merge_word_and_doubleword() {
    use r5900::GeneralRegister as R;
    let c = Contract::default();
    let signed: bool = kani::any();
    let ra = Value::Entry(R::RA);
    let narrowed = ra.load(4, signed, &c);
    let mixed = if kani::any() {
        ra.join(narrowed, &c)
    } else {
        narrowed.join(ra, &c)
    };
    assert!(mixed.returns_to_caller());
    assert!(!mixed.matches_entry(R::RA, &c));
    // An unrelated spill can share all 32 low bits in some executions
    // but cannot justify JR on every path.
    let register = R::new(kani::any::<u8>() & 31).unwrap();
    kani::assume(register != R::RA && register != R::ZERO && register != R::SP);
    assert!(!mixed.join(Value::Entry(register), &c).returns_to_caller());
}

#[cfg(feature = "vr4300")]
#[kani::proof]
#[kani::unwind(3)]
fn interval_join() {
    use vr4300::GeneralRegister as R;
    let (a, b, c, d, x, y): (u64, u64, u64, u64, u64, u64) = kani::any();
    kani::assume(a <= b && c <= d && x <= y);
    let contract = Contract::<R>::default();
    let joined = Value::Range(a, b).join(Value::Range(c, d), &contract);
    let wanted = x..=y;
    assert_eq!(
        joined.within(&contract, &wanted),
        wanted.contains(&a) && wanted.contains(&b) && wanted.contains(&c) && wanted.contains(&d)
    );
}

#[cfg(feature = "r5900")]
#[kani::proof]
#[kani::unwind(4)]
fn simultaneous_results_and_upper_clobber() {
    use super::{Output, values::Registers};
    use r5900::GeneralRegister as R;
    let (a, b, upper): (u64, u64, u64) = kani::any();
    let keep: bool = kani::any();
    let mut state = Registers {
        low: [Value::Unknown; 32],
        high: [Value::Unknown; 32],
    };
    state.assign(R::A0, Value::constant(a));
    state.assign(R::A1, Value::constant(b));
    state.high[4] = Value::constant(upper);
    let saved = [R::A0];
    let contract = Contract {
        returns: &[(R::A0, Output::Entry(R::A1)), (R::A1, Output::Entry(R::A0))],
        preserves_upper: if keep { &saved } else { &[] },
        ..Default::default()
    };
    let next = state.after_call(&contract);
    let empty = Contract::default();
    assert_eq!(next.low[4].exact(&empty), Some(b));
    assert_eq!(next.low[5].exact(&empty), Some(a));
    assert_eq!(next.high[4].exact(&empty), keep.then_some(upper));
}
