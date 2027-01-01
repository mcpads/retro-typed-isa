//! Properties of the compiled Rust paths. Expected endpoints use a wider
//! address space and expected permissions use individual transfers.
#![cfg(kani)]

#[path = "../predicates/inputs.rs"]
pub mod inputs;
#[cfg(any(feature = "codecs", feature = "risc"))]
#[path = "../predicates/arm.rs"]
pub mod predicate;

#[cfg(feature = "codecs")]
mod branch;
#[cfg(feature = "direct")]
mod direct;
#[cfg(feature = "extensions")]
mod extensions;
#[cfg(feature = "intel")]
mod intel;
#[cfg(feature = "codecs")]
mod mos;
#[cfg(feature = "risc")]
mod risc;
#[cfg(feature = "variable")]
mod variable;
#[cfg(feature = "codecs")]
mod vmmul;

use program_analysis::{
    ByteSpan,
    alignment::{self, Access, Error},
    bounds::StridedSpan,
    memory::{Policy, Reason, StridedViolation},
};
use typed_isa_core::AccessKind::{Read, Write};

#[kani::proof]
fn contiguous_span() {
    let first: u32 = kani::any();
    let width: u32 = kani::any();
    let end = u64::from(first) + u64::from(width);
    let result = ByteSpan::new(first, width);
    assert_eq!(result.is_some(), width != 0 && end <= 1 << 32);
    if let Some(span) = result {
        assert_eq!(span.first(), first);
        assert_eq!(u64::from(span.last()) + 1, end);
    }
}

#[kani::proof]
fn indexed_extent() {
    let base: u32 = kani::any();
    let first: u32 = kani::any();
    let last: u32 = kani::any();
    let stride: u32 = kani::any();
    let width: u32 = kani::any();
    // The exclusive end is at most (2^32-1)^2 + 2*(2^32-1) = 2^64-1.
    let at = |i: u32| u64::from(base) + u64::from(i) * u64::from(stride);
    let end = at(last) + u64::from(width);
    let result = ByteSpan::indexed(base, first..=last, stride, width);
    assert_eq!(
        result.is_some(),
        first <= last && stride != 0 && width != 0 && at(first) < 1 << 32 && end <= 1 << 32
    );
    if let Some(span) = result {
        assert_eq!(u64::from(span.first()), at(first));
        assert_eq!(u64::from(span.last()) + 1, end);
    }
}

// A protected interval may touch either end or fall entirely into a gap.
#[kani::proof]
#[kani::unwind(5)]
fn first_overlap() {
    let base: u32 = kani::any();
    let width = u32::from(kani::any::<u8>()) + 1;
    let lo: u32 = kani::any();
    let len: u32 = kani::any();
    let end = u64::from(lo) + u64::from(len);
    // Establish valid inputs independently. Reject a lost span or table
    // instead of silently removing that input from the proof.
    if len == 0 || end > 1 << 32 || u64::from(base) + 32 + u64::from(width) > 1 << 32 {
        return;
    }
    let area = ByteSpan::new(lo, len).unwrap();
    let table = StridedSpan::new(base, 2..=4, 8, width, 1).unwrap();
    let expected = (2u32..=4).find(|&i| {
        let start = u64::from(base) + 8 * u64::from(i);
        start < end && u64::from(lo) < start + u64::from(width)
    });
    assert_eq!(table.first_overlap(area), expected);
}

#[kani::proof]
#[kani::unwind(5)]
fn aligned_word_series() {
    let base: u32 = kani::any();
    let stride: u32 = kani::any();
    let result = alignment::check_indexed(base, 1..=3, stride, 4, 4);
    let at = |i: u64| u64::from(base) + i * u64::from(stride);
    let expected = if stride == 0 {
        Err(Error::InvalidLayout)
    } else if at(3) + 4 > 1 << 32 {
        Err(Error::Overflow)
    } else if let Some(address) = [at(1), at(2), at(3)].into_iter().find(|a| a & 3 != 0) {
        Err(Error::Misaligned {
            address: address as u32,
            alignment: 4,
        })
    } else {
        Ok((at(1) as u32, (at(3) + 3) as u32))
    };
    assert_eq!(result.map(|x| (x.first(), x.last())), expected);
}

// Every nonempty interval, including the one whose length exceeds u32.
fn interval() -> ByteSpan {
    let a: u32 = kani::any();
    let b: u32 = kani::any();
    match a.abs_diff(b).checked_add(1) {
        Some(width) => ByteSpan::new(a.min(b), width).unwrap(),
        None => ByteSpan::ALL,
    }
}

#[kani::proof]
#[kani::unwind(4)]
fn protection_order() {
    let bytes = interval();
    let kind = if kani::any() { Read } else { Write };
    let policy = Policy {
        readable: &[interval()],
        writable: &[interval(), interval()],
        protected: &[interval(), interval()],
    };
    let actual = policy.check(Access { kind, bytes });
    let allowed = if kind == Read {
        policy.readable
    } else {
        policy.writable
    };
    // Start with the result for a denied access. Provisionally accept only
    // if one interval covers the entire transfer. Earlier blocks win.
    let mut expected = Err(Reason::Outside { bytes });
    for area in allowed {
        if area.first() <= bytes.first() && area.last() >= bytes.last() {
            expected = Ok(());
        }
    }
    if kind == Write {
        for region in [1, 0] {
            let area = policy.protected[region];
            let address = area.first().max(bytes.first());
            if address <= area.last().min(bytes.last()) {
                expected = Err(Reason::Protected { region, address });
            }
        }
    }
    assert_eq!(actual, expected);
}

#[kani::proof]
#[kani::unwind(4)]
fn strided_policy() {
    let spans = StridedSpan::new(0, 1..=3, 4, 2, 1).unwrap();
    let policy = Policy {
        readable: &[],
        writable: &[ByteSpan::new(4, 6).unwrap()],
        protected: &[interval(), interval()],
    };
    let expected = (1..=3).find_map(|index| {
        let bytes = ByteSpan::new(4 * index, 2).unwrap();
        let reason = policy.check(Access { kind: Write, bytes }).err()?;
        Some(StridedViolation { index, reason })
    });
    assert_eq!(policy.check_strided(Write, spans).err(), expected);
}

// Compare widened, half-open intervals. A signed 16-bit start and a
// nonempty u8 extent need at most one translated copy on either side.
#[cfg(any(feature = "intel", feature = "variable"))]
fn stack_regions(
    wide: bool,
    relation: impl Fn((i16, u8), (i16, u8)) -> typed_isa_core::StorageRelation,
) {
    use typed_isa_core::StorageRelation::*;
    let a: i16 = kani::any();
    let b: i16 = kani::any();
    let n: u8 = kani::any();
    let m: u8 = kani::any();
    kani::assume(n > 0 && m > 0);
    let period = if wide { 1i64 << 32 } else { 1i64 << 16 };
    let intersects = |delta: i64| {
        let x = i64::from(a);
        let y = i64::from(b) + delta;
        x < y + i64::from(m) && y < x + i64::from(n)
    };
    let want = if a == b && n == m {
        Same
    } else if intersects(-period) || intersects(0) || intersects(period) {
        Overlapping
    } else {
        Disjoint
    };
    assert_eq!(relation((a, n), (b, m)), want);
}
