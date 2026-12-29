//! NEC U11301E. Compare 16-bit index motion to signed, widened arithmetic,
//! MOVS overlap to a forward byte witness, and stops to actual subtractions.
use super::*;

fn position(start: u16, backward: bool, word: bool, k: u16) -> u32 {
    let distance = i32::from(k) * if word { 2 } else { 1 };
    let delta = if backward { -distance } else { distance };
    (i32::from(start) + delta).rem_euclid(65536) as u32
}

// Any possible unsupported word witnesses a first visit at or before it.
// Conversely a reported visit really starts the word at FFFFh.
#[kani::proof]
fn first_word_crossing() {
    let (start, backward, k): (u16, bool, u16) = kani::any();
    let first = inputs::first_straddle(start, backward);
    if position(start, backward, true, k) + 2 > 65536 {
        assert!(first.is_some_and(|i| i <= k));
    }
    if let Some(i) = first {
        assert_eq!(position(start, backward, true, i), 65535);
    }
}

// Every returned writer reaches the byte. No arbitrary earlier writer
// that reaches it can be more recent than the one reported.
#[kani::proof]
fn last_word_or_byte_writer() {
    let (seg, off, before, j): (u16, u16, u16, u16) = kani::any();
    let (word, backward): (bool, bool) = kani::any();
    let address = kani::any::<u32>() % 1048576;
    let width = if word { 2 } else { 1 };
    // A word beginning at offset FFFFh is outside the contract. For odd
    // DI the allowed prefix is precisely the unwrapped range within 1..FFFDh.
    if word && off % 2 == 1 && before > 0 {
        let delta = 2 * (i32::from(before) - 1);
        let end = i32::from(off) + if backward { -delta } else { delta };
        kani::assume(off < 65535 && (1..=65533).contains(&end));
    }
    let hits = |i| {
        let low = 16 * u32::from(seg) + position(off, backward, word, i);
        low % 1048576 == address || word && (low + 1) % 1048576 == address
    };
    let latest = trace::prior_writer(CodeLocation { seg, off }, width, backward, address, before);
    if let Some(i) = latest {
        assert!(i < before && hits(i));
    }
    if j < before && hits(j) {
        assert!(latest.is_some_and(|i| i >= j));
    }
}

// Consider the last subtraction of a decoded scan, for every byte or
// word and comparison rule. The decoder and planner are exercised by the
// separate wire cases. The symbolic count and proposed exit are unbounded
// within their architectural widths. CX=0 even preserves impossible pairs.
#[kani::proof]
#[kani::unwind(5)]
fn comparison_stops() {
    let (cx, k, di): (u16, u16, u16) = kani::any();
    let (a, b): (u16, u16) = kani::any();
    let (backward, word): (bool, bool) = kani::any();
    let before: (bool, bool) = kani::any();
    let (stop, continues) = match kani::any::<u8>() % 4 {
        0 => (Stop::Unequal, a == b),
        1 => (Stop::Equal, a != b),
        2 => (Stop::NoBorrow, a < b),
        _ => (Stop::Borrow, a >= b),
    };
    let r = Repeat {
        operation: Operation::Scan,
        width: if word { 2 } else { 1 },
        stop: Some(stop),
        cx,
        si: None,
        di: Some(di),
        backward,
        operands: [
            Some(Operand {
                role: Role::Destination,
                kind: AccessKind::Read,
                start: CodeLocation { seg: 0, off: di },
            }),
            None,
        ],
    };
    let end = r.exit(k);
    assert_eq!(end.is_some(), k <= cx && (cx == 0 || k > 0));
    if let Some(e) = end {
        assert_eq!(u32::from(e.cx) + u32::from(k), u32::from(cx));
        assert_eq!(e.di.map(u32::from), Some(position(di, backward, word, k)));
        assert_eq!(e.si, None);
        if cx == 0 {
            assert_eq!(e.flags, Flags::Unchanged);
        } else {
            let difference = i32::from(a) - i32::from(b);
            assert_eq!(
                e.flags.permits(before, (difference == 0, difference < 0)),
                k == cx || !continues
            );
            assert!(!e.flags.permits(before, (true, true)));
        }
    }
}
