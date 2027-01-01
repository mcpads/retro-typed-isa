use super::{ByteRegister as R, ByteSpan, Scan, roles};

// Pan Docs r8 selectors. HL is the cursor and A the accumulator.
fn selector() -> u8 {
    let id = kani::any::<u8>() & 7;
    kani::assume(id != 6); // [HL] is not a byte register.
    id
}

fn register(id: u8) -> R {
    match id {
        0 => R::B,
        1 => R::C,
        2 => R::D,
        3 => R::E,
        4 => R::H,
        5 => R::L,
        7 => R::A,
        _ => unreachable!(),
    }
}

#[kani::proof]
#[kani::unwind(5)]
fn live_roles() {
    let [a, b, c, d] = [selector(), selector(), selector(), selector()];
    let bit = |i| 1u8 << i;
    let counters = bit(a) | bit(b);
    let pair = roles(0, [a, b].map(register));
    assert_eq!(pair.is_ok(), (counters & 15).count_ones() == 2);
    if let Ok([x, y]) = pair {
        assert_eq!([x.field(), y.field()], [a, b]);
    }
    let all = roles(0, [a, b, c, d].map(register));
    assert_eq!(all.is_ok(), counters | bit(c) | bit(d) == 15);
    if let Ok([w, x, y, z]) = all {
        assert_eq!([w.field(), x.field(), y.field(), z.field()], [a, b, c, d]);
    }
}

#[kani::proof]
fn capacity_and_exits() {
    let (base, bytes): (u32, u32) = kani::any();
    let (start, end, reject): (u16, u16, u16) = kani::any();
    kani::assume(start < end);
    let width = if kani::any() { 1 } else { 2 };
    let found = ByteSpan::new(base, bytes).and_then(|source| {
        Scan {
            source,
            remaining: R::B,
            length: R::C,
            reject,
        }
        .capacity(&(start..end), width)
        .ok()
    });
    let slots = bytes / width;
    let fits = (1..=255).contains(&slots)
        && slots * width == bytes
        && u64::from(base) + u64::from(bytes) < 65536
        && (reject < start || reject > end);
    assert_eq!(found.map(u32::from), fits.then_some(slots));
}
