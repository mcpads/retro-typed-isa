//! A join receives two snapshots with the same register order. Test the
//! real merge with a symbolic concrete word and a shared entry state.
use super::{KnownBits, RegisterValue, RegisterValue::*, RegisterValues};

#[kani::proof]
#[kani::unwind(5)]
fn projected_alternatives() {
    let [a, b, c, m]: [u32; 4] = kani::any();
    let bits = KnownBits::from_values(&[a, b, c]);
    let answer = a & m;
    let unanimous = answer == b & m && answer == c & m;
    assert_eq!(bits.masked(m), unanimous.then_some(answer));
    assert_eq!(bits.ones() & bits.zeros(), 0);
}

#[kani::proof]
fn projected_interval() {
    let [lo, hi, m]: [u32; 3] = kani::any();
    kani::assume(lo <= hi);
    let bits = UnsignedRange::<bool> { min: lo, max: hi }.known_bits();
    // The least significant selected bit toggles at every multiple
    // of its place value. The next toggle witnesses any disagreement.
    // For a zero mask the next boundary is above the whole domain.
    let shift = m.trailing_zeros();
    let next = ((u64::from(lo) >> shift) + 1) << shift;
    if next <= u64::from(hi) {
        assert_ne!(lo & m, (next as u32) & m);
        assert_eq!(bits.masked(m), None);
    } else {
        let v: u32 = kani::any();
        kani::assume(lo <= v && v <= hi);
        assert_eq!(bits.masked(m), Some(v & m));
    }
}

// Feed a pair of possible entry values and an unrelated old destination
// through the real return projection. The numeric transfer has its own
// parallel-return harness. No heap allocation is needed for this relation.
#[cfg(feature = "sh2-core")]
#[kani::proof]
#[kani::unwind(5)]
fn projected_returns() {
    use sh2::Register as R;
    let [a, b, m, stale]: [u32; 4] = kani::any();
    let keep: bool = kani::any();
    let d: i32 = kani::any();
    let saved = [R::R9];
    let inputs = [
        (R::R9, KnownBits::from_values(&[a, b])),
        (R::R4, KnownBits::constant(stale)),
    ];
    let returns = [(
        R::R4,
        EntryOffset {
            base: R::R9,
            offset: d,
        },
    )];
    let mut source = KnownBits::UNKNOWN;
    let mut dest = KnownBits::UNKNOWN;
    for (reg, bits) in
        RegisterValues::returned_bits(&inputs, if keep { &saved } else { &[] }, &returns)
    {
        match reg {
            R::R9 => source = bits,
            R::R4 => dest = bits,
            _ => unreachable!(),
        }
    }
    let agree = (a & m == b & m).then_some(a & m);
    let unknown = (m == 0).then_some(0);
    assert_eq!(source.masked(m), if keep { agree } else { unknown });
    assert_eq!(dest.masked(m), if d == 0 { agree } else { unknown });
}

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
    let snapshot =
        |v: [RegisterValue<bool>; 2]| RegisterValues::new(vec![(false, v[0]), (true, v[1])]);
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

#[cfg(feature = "allegrex-core")]
#[kani::proof]
#[kani::unwind(4)]
fn annul_or_resume() {
    use crate::RegisterProfile;
    use allegrex::{
        Allegrex, AnalysisPoint, GeneralRegister as R, Instruction, Location::GeneralRegister as G,
        LogicalImmediateOperation as Op, VfpuPrefixState,
    };
    use typed_isa_core::PathAction;
    let (incoming, immediate, call): (u32, u16, bool) = kani::any();
    let point = AnalysisPoint::new(0x1004, VfpuPrefixState::inactive());
    let op = Instruction::LogicalImmediate {
        operation: Op::ExclusiveOr,
        source: R::V0,
        destination: R::V0,
        immediate,
    };
    let value = G(R::V0);
    let zero = G(R::ZERO);
    let original = RegisterValues::new(vec![(zero, Constant(0)), (value, Constant(incoming))]);
    let slot = Allegrex::value(&op, &point, &value, |l| original.get(l));
    // Toggle exactly the selected low bits. Upper bits cannot change.
    let expected = incoming ^ u32::from(immediate);
    assert!(slot == Constant(expected));
    let mut state = RegisterValues::new(vec![(zero, Constant(0)), (value, slot)]);
    state.finish_step::<Allegrex>(if call {
        PathAction::ResumeCall
    } else {
        PathAction::Continue
    });
    assert!(state.get(&zero) == Constant(0));
    assert!(state.get(&value) == if call { Unknown } else { Constant(expected) });
    let both = original.join(&state);
    // A bypass can agree with a slot only if it has no effect.
    assert!(
        both.get(&value)
            == if call || immediate != 0 {
                Unknown
            } else {
                Constant(incoming)
            }
    );
    assert!(both.get(&zero) == Constant(0));
}
